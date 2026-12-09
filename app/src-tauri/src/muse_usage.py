"""Read Muse (muse.ai) plan usage for ZTKN. Prints one JSON line to stdout.

Run by ZTKN with the Muse app's own Python:
    <muse_dir>/.venv/Scripts/python.exe -I -c <this file> <muse_dir> <cache_file>

muse.ai has no public usage API. Its settings page reads usage through a Next.js
server action ("fetchSubscriptionAction"), so this calls that action with the Muse
app's stored login cookies. The Muse app's gateway module is reused on purpose:
  - muse.ai's edge requires a Chrome TLS fingerprint (curl_cffi impersonation);
  - muse.ai rotates the session cookies, and the gateway writes rotations back to
    the Muse app's session.json. Without that, the stored session would go stale.

The action id changes on every muse.ai deploy. The last working id is kept in
<cache_file>; when a call with it fails, the id is looked up again by following the
settings page's JS chunks (about 1,400 static files, so only on failure).
Never retries in a loop: one attempt with the cached id, at most one lookup, one more
attempt. Cookie values are never printed.
"""
import json
import os
import re
import sys

MUSE_DIR, CACHE = sys.argv[1], sys.argv[2]
sys.path.insert(0, os.path.join(MUSE_DIR, "src", "gateway_py"))
import gateway as gw  # noqa: E402

ACTION_NAME = "fetchSubscriptionAction"
CHUNK_RE = re.compile(r'static/immutable/chunks/[A-Za-z0-9_.-]+\.js')
ACTION_RE = re.compile(r'createServerReference\)\("([0-9a-f]{40,44})",[^)]*"' + ACTION_NAME + r'"\)')
MAX_CHUNKS = 4000  # the crawl found ~1,400; stop well above that instead of running away


def out(obj):
    print(json.dumps(obj, ensure_ascii=False))
    sys.exit(0)


def headers():
    return gw._hatch_headers(gw.load_cookie_header())


def find_action_id():
    r = gw.http.get(gw.ORIGIN + "/settings", headers=headers(), impersonate="chrome", timeout=30)
    gw.persist_rotated_cookies(r)
    if r.status_code != 200:
        raise RuntimeError(f"settings page HTTP {r.status_code}")
    seen, queue = set(), [p.split("/")[-1] for p in CHUNK_RE.findall(r.text)]
    while queue and len(seen) < MAX_CHUNKS:
        name = queue.pop()
        if name in seen:
            continue
        seen.add(name)
        js = gw.http.get(gw.ORIGIN + "/_next/static/immutable/chunks/" + name,
                         impersonate="chrome", timeout=30).text
        m = ACTION_RE.search(js)
        if m:
            return m.group(1)
        queue.extend(p.split("/")[-1] for p in CHUNK_RE.findall(js) if p.split("/")[-1] not in seen)
    raise RuntimeError(f"{ACTION_NAME} not found in {len(seen)} chunks")


def call(action_id):
    h = headers()
    h.update({"Accept": "text/x-component", "Next-Action": action_id,
              "Content-Type": "text/plain;charset=UTF-8", "Referer": gw.ORIGIN + "/settings"})
    r = gw.http.post(gw.ORIGIN + "/settings", headers=h, data=json.dumps([{"includeAgreement": True}]),
                     impersonate="chrome", timeout=30)
    gw.persist_rotated_cookies(r)
    if r.status_code != 200:
        return None
    for line in r.text.split("\n"):
        m = re.match(r'^[0-9a-f]+:(\{.*\})\s*$', line)
        if m and '"subscription"' in line:
            d = json.loads(m.group(1))
            if d.get("success") and d.get("subscription"):
                return d["subscription"]
    return None


def main():
    try:
        cached = json.load(open(CACHE, encoding="utf-8")).get("actionId")
    except (OSError, ValueError):
        cached = None
    sub = call(cached) if cached else None
    action_id = cached
    if sub is None:
        action_id = find_action_id()
        sub = call(action_id)
        if sub is None:
            out({"ok": False, "error": f"{ACTION_NAME} returned no subscription"})
        with open(CACHE, "w", encoding="utf-8") as f:
            json.dump({"actionId": action_id}, f)
    usage = sub.get("usage") or {}
    total, balance = sub.get("topupTotal"), sub.get("topupBalance")
    out({
        "ok": True,
        "tier": (sub.get("tier") or {}).get("name"),
        "weeklyPct": usage.get("percentUsed"),
        "weeklyResetsAt": usage.get("resetsAt"),  # epoch seconds
        "topupPct": (1 - balance / total) * 100 if total and balance is not None else None,
    })


try:
    main()
except Exception as e:  # report, never raise: ZTKN reads one JSON line
    out({"ok": False, "error": f"{type(e).__name__}: {e}"})
