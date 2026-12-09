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
<cache_file>. The id is looked up again only when muse.ai says it is gone
(HTTP 409 with "x-nextjs-action-not-found", measured 2026-12-10); any other failure
is reported as is. A lookup follows the settings page's JS chunks (about 1,400 static
files), spaced out, and runs at most once per LOOKUP_MIN_GAP_S, so a renamed action
cannot turn into repeated crawls. Never retries in a loop. Cookie values are never printed.
"""
import json
import os
import re
import sys
import time

MUSE_DIR, CACHE = sys.argv[1], sys.argv[2]
sys.path.insert(0, os.path.join(MUSE_DIR, "src", "gateway_py"))
import gateway as gw  # noqa: E402

ACTION_NAME = "fetchSubscriptionAction"
CHUNK_RE = re.compile(r'static/immutable/chunks/[A-Za-z0-9_.-]+\.js')
ACTION_RE = re.compile(r'createServerReference\)\("([0-9a-f]{40,44})",[^)]*"' + ACTION_NAME + r'"\)')
MAX_CHUNKS = 3000          # the crawl found ~1,400; stop above that instead of running away
CHUNK_GAP_S = 0.1          # spacing between static-file requests during a lookup
LOOKUP_MIN_GAP_S = 6 * 3600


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
        time.sleep(CHUNK_GAP_S)
    raise RuntimeError(f"{ACTION_NAME} not found in {len(seen)} chunks")


def call(action_id):
    """("ok", subscription) / ("stale", None) when muse.ai no longer knows the id / ("error", message)."""
    h = headers()
    h.update({"Accept": "text/x-component", "Next-Action": action_id,
              "Content-Type": "text/plain;charset=UTF-8", "Referer": gw.ORIGIN + "/settings"})
    r = gw.http.post(gw.ORIGIN + "/settings", headers=h, data=json.dumps([{"includeAgreement": True}]),
                     impersonate="chrome", timeout=30)
    gw.persist_rotated_cookies(r)
    if r.status_code == 409 and r.headers.get("x-nextjs-action-not-found"):
        return "stale", None
    if r.status_code != 200:
        return "error", f"HTTP {r.status_code}"
    for line in r.text.split("\n"):
        m = re.match(r'^[0-9a-f]+:(\{.*\})\s*$', line)
        if m and '"subscription"' in line:
            d = json.loads(m.group(1))
            if d.get("success") and d.get("subscription"):
                return "ok", d["subscription"]
            return "error", d.get("error") or "no subscription in response"
    return "error", "no subscription in response"


TOKENS_LEFT_RE = re.compile(r'\(([\d.,]+)\s*([KMBT]?)\s*tokens left\)', re.I)
SCALE = {"": 1, "K": 1e3, "M": 1e6, "B": 1e9, "T": 1e12}


def tokens_left(label):
    """Tokens left as shown on the settings page, e.g. "21% used (5.5B tokens left)" -> 5.5e9.

    topupBalance is not in tokens (measured: balance 221,461,065 while the page says 5.5B
    tokens left), so the page's own label is the only token count available.
    """
    m = TOKENS_LEFT_RE.search(label or "")
    return float(m.group(1).replace(",", "")) * SCALE[m.group(2).upper()] if m else None


def load_cache():
    try:
        with open(CACHE, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save_cache(cache):
    with open(CACHE, "w", encoding="utf-8") as f:
        json.dump(cache, f)


def main():
    cache = load_cache()
    state, result = ("stale", None)
    if cache.get("actionId"):
        state, result = call(cache["actionId"])
    if state == "stale":
        since = time.time() - cache.get("lastLookup", 0)
        if since < LOOKUP_MIN_GAP_S:
            out({"ok": False, "error": f"{ACTION_NAME} id is stale; next lookup in {int((LOOKUP_MIN_GAP_S - since) / 60)} min"})
        cache["lastLookup"] = time.time()
        save_cache(cache)  # record the attempt first, so a crash cannot cause back-to-back crawls
        cache["actionId"] = find_action_id()
        save_cache(cache)
        state, result = call(cache["actionId"])
    if state != "ok":
        out({"ok": False, "error": result if state == "error" else f"{ACTION_NAME} still unavailable after lookup"})
    sub = result
    usage = sub.get("usage") or {}
    total, balance = sub.get("topupTotal"), sub.get("topupBalance")
    out({
        "ok": True,
        "tier": (sub.get("tier") or {}).get("name"),
        "weeklyPct": usage.get("percentUsed"),
        "weeklyResetsAt": usage.get("resetsAt"),  # epoch seconds
        "topupPct": (1 - balance / total) * 100 if total and balance is not None else None,
        "topupTokensLeft": tokens_left(sub.get("topupRowValueLabel")),
    })


try:
    main()
except Exception as e:  # report, never raise: ZTKN reads one JSON line
    out({"ok": False, "error": f"{type(e).__name__}: {e}"})
