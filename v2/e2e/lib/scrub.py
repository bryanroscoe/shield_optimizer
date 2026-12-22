"""Replace everything private in text a device printed, before it can be committed.

    scrub.py <raw-dir> <out-dir> <model>       a device profile (capture-device.sh)
    scrub.py --cassette <in.jsonl> <out.jsonl> a recorded live run (testadb.mjs)

The same value always gets the same replacement, across every file or line of one call.
"""
import ipaddress, json, os, re, sys

PROP = re.compile(r"^(\[([^\]]+)\]: \[)(.*)(\])$")
SETTING = re.compile(r"^(([A-Za-z0-9_.\-]+)=)(.*)()$")

def kv(line):
    m = PROP.match(line) or SETTING.match(line)
    return (m.group(1), m.group(2), m.group(3), m.group(4)) if m else None

NAME_KEYS = re.compile(r"^(device_name|bluetooth_name|friendly_name|device_friendly_name|"
                       r"persist\.sys\.device_name|net\.hostname|persist\.sys\.friendly_name|"
                       r"persist\.vendor\.device_name|wifi_p2p_device_name|"
                       r"ro\.boot\.hostname|bluetooth\.device\.name|persist\.bluetooth\.name|"
                       r".*netbios.*)$", re.I)
TZ_KEYS = re.compile(r"^(persist\.sys\.timezone|time_zone|timezone)$", re.I)
SSID_KEYS = re.compile(r"ssid", re.I)
SECRET_KEYS = re.compile(r"(^android_id$|bluetooth_address|advertising_id|token|gaia|account|"
                         r"wifimacaddr|btmacaddr|ethaddr|^ro\.boot\.mac$|imei|meid|iccid|imsi|"
                         r"msisdn|phone_number|line1|^ro\.boot\.cpuid$|instance_id|install_id|session_id|"
                         r"client_id|private_dns_specifier|global_http_proxy_host)", re.I)


def scrub(files, model, literals=None):
    """`files` maps a name to its text; `literals` maps extra exact strings to replacements."""
    neutral = f"Test {model}" if model else "Test Device"
    scrubbed = {}
    originals, ssids = set(), set()
    for text in files.values():
        for line in text.split("\n"):
            p = kv(line)
            if not p:
                continue
            _, k, v, _ = p
            v = v.strip()
            if not v or v in ("null", "0", "1"):
                continue
            if NAME_KEYS.search(k) and v != model:
                originals.add(v)
            if SSID_KEYS.search(k):
                ssids.add(v.strip('"'))
        for m in re.finditer(r'\bSSID\b["\']?\s*[:=]\s*"([^"\n]+)"', text, re.I):
            ssids.add(m.group(1))
    ssids -= {"", "<unknown ssid>", "TestSSID"}

    extra = [s.strip() for s in os.environ.get("CAPTURE_EXTRA_REDACT", "").splitlines() if s.strip()]

    # A personal phone's installed apps say a lot about its owner (bank, doctor, city, employer), so
    # --anonymize-third-party renames every non-system package to com.example.appN in every file,
    # consistently, keeping the list's shape. System packages and --keep-package names stay.
    pkg_map = {}
    if os.environ.get("CAPTURE_ANONYMIZE") == "1":
        def pkgs(rel):
            return {l[len("package:"):].strip() for l in files.get(rel, "").split("\n") if l.startswith("package:")}
        keep = {p.strip() for p in os.environ.get("CAPTURE_KEEP_PKGS", "").splitlines() if p.strip()}
        third = (pkgs("pm-list-packages-3.txt") | (pkgs("pm-list-packages-u.txt") - pkgs("pm-list-packages-s.txt"))) - keep
        for i, p in enumerate(sorted(third), 1):
            pkg_map[p] = f"com.example.app{i}"
    PKG_RE = (re.compile(r"(?<![\w.])(" + "|".join(re.escape(p) for p in sorted(pkg_map, key=len, reverse=True)) + r")(?![\w])")
              if pkg_map else None)

    ip4_map, ip6_map, mac_map = {}, {}, {}
    CGNAT = ipaddress.ip_network("100.64.0.0/10")
    DOC4 = ipaddress.ip_network("192.0.2.0/24")

    IP4 = re.compile(r"(?<![0-9A-Za-z.])((?:\d{1,3}\.){3}\d{1,3})(?![\w]|\.\d)")
    def sub_ip4(m):
        s = m.group(1)
        try:
            a = ipaddress.IPv4Address(s)
        except ValueError:
            return s
        if a.is_loopback or a.is_unspecified or s.startswith("255.") or a in DOC4:
            return s
        if not (a.is_private or a in CGNAT):
            return s
        if s not in ip4_map:
            ip4_map[s] = f"192.0.2.{len(ip4_map) + 1}"
        return ip4_map[s]

    MAC = re.compile(r"(?<![0-9A-Za-z:-])((?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2})(?![0-9A-Za-z:-])")
    def sub_mac(m):
        s = m.group(1)
        low = s.lower().replace("-", ":")
        if low in ("00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff") or low.startswith("02:00:00:00:00:"):
            return s
        if low not in mac_map:
            mac_map[low] = "02:00:00:00:00:%02x" % (len(mac_map) + 1)
        return mac_map[low]

    IP6 = re.compile(r"(?<![0-9A-Za-z:])([0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7})(?![\w:])")
    def sub_ip6(m):
        s = m.group(1)
        if "::" not in s and s.count(":") != 7:
            return s
        try:
            a = ipaddress.IPv6Address(s)
        except ValueError:
            return s
        if a.is_loopback or a.is_unspecified or a in ipaddress.ip_network("2001:db8::/32"):
            return s
        if s not in ip6_map:
            ip6_map[s] = f"2001:db8::{len(ip6_map) + 1:x}"
        return ip6_map[s]

    EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}")

    def scrub_kv_line(line):
        p = kv(line)
        if not p:
            return line
        pre, key, val, post = p
        if not val.strip() or val.strip() == "null":
            return line
        if SECRET_KEYS.search(key):
            return pre + "REDACTED" + post
        if TZ_KEYS.search(key):
            return pre + "Etc/UTC" + post
        if SSID_KEYS.search(key):
            return pre + "TestSSID" + post
        if NAME_KEYS.search(key) and val != model:
            return pre + neutral + post
        return line

    for rel in sorted(files):
        text = "\n".join(scrub_kv_line(l) for l in files[rel].split("\n"))
        if PKG_RE:
            text = PKG_RE.sub(lambda m: pkg_map[m.group(1)], text)
            text = re.sub(r"\b(com\.example\.app\d+)/[\w.$]+", r"\1/\1.Component", text)
            rel = PKG_RE.sub(lambda m: pkg_map[m.group(1)], rel)
        for value in sorted(literals or {}, key=len, reverse=True):
            text = text.replace(value, literals[value])
        for o in sorted(originals, key=len, reverse=True):
            if len(o) >= 3:
                text = text.replace(o, neutral)
        for s in sorted(ssids, key=len, reverse=True):
            if len(s) >= 2:
                text = re.sub(r"(?<![\w])" + re.escape(s) + r"(?![\w])", "TestSSID", text)
        for e in extra:
            text = re.sub(re.escape(e), "REDACTED", text, flags=re.I)
        text = re.sub(r'(\bSSID\b["\']?\s*[:=]\s*)"[^"\n]*"', r'\1"TestSSID"', text, flags=re.I)
        text = EMAIL.sub("user@example.com", text)
        text = MAC.sub(sub_mac, text)
        text = IP6.sub(sub_ip6, text)
        text = IP4.sub(sub_ip4, text)
        scrubbed[rel] = text
    return scrubbed

def read_profile(raw):
    files = {}
    for root, _, names in os.walk(raw):
        for n in names:
            p = os.path.join(root, n)
            with open(p, encoding="utf-8", errors="replace") as fh:
                files[os.path.relpath(p, raw)] = fh.read().replace("\r\n", "\n").replace("\r", "\n")
    return files

def scrub_profile(raw, out, model):
    for rel, text in scrub(read_profile(raw), model).items():
        dest = os.path.join(out, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "w", encoding="utf-8") as fh:
            fh.write(text)

def scrub_cassette(source, dest):
    """Line 1 is the header. An `identity` line holds the TV's full getprop and settings, which
    name the values to look for everywhere else; it is dropped from the output."""
    with open(source, encoding="utf-8") as fh:
        lines = [json.loads(l) for l in fh if l.strip()]
    header = lines[0]
    files = {}
    def visit(value, path):
        if isinstance(value, str):
            files[path] = value.replace("\r\n", "\n")
        elif isinstance(value, list):
            for i, v in enumerate(value):
                visit(v, f"{path}/{i}")
        elif isinstance(value, dict):
            for k, v in value.items():
                visit(v, f"{path}/{k}")
    def rebuild(value, path):
        if isinstance(value, str):
            return clean[path]
        if isinstance(value, list):
            return [rebuild(v, f"{path}/{i}") for i, v in enumerate(value)]
        if isinstance(value, dict):
            return {k: rebuild(v, f"{path}/{k}") for k, v in value.items()}
        return value
    for i, line in enumerate(lines):
        visit(line, f"{i:06d}")
    literals = {header["serial"]: "TESTTV0000001"}
    for line in lines:
        if line["kind"] != "identity":
            continue
        for row in line["text"].split("\n"):
            p = kv(row)
            if p and SECRET_KEYS.search(p[1]) and len(p[2].strip()) >= 6 and p[2].strip() not in ("null", "REDACTED"):
                literals[p[2].strip()] = "REDACTED"
    clean = scrub(files, header.get("model", ""), literals)
    with open(dest, "w", encoding="utf-8") as fh:
        for i, line in enumerate(lines):
            if line["kind"] != "identity":
                fh.write(json.dumps(rebuild(line, f"{i:06d}"), ensure_ascii=False) + "\n")

if __name__ == "__main__":
    if sys.argv[1] == "--cassette":
        scrub_cassette(sys.argv[2], sys.argv[3])
    else:
        scrub_profile(*sys.argv[1:4])
