//! Built-in standalone HBrowser utility plugins seeded into `portable-data/plugins/`.
//! Zero dependency on Antigravity skills — every plugin runs directly with HBrowser.

use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub struct BuiltinPluginSpec {
    pub id: &'static str,
    pub manifest_json: String,
    pub entry_file: &'static str,
    pub entry_code: &'static str,
    pub readme_md: &'static str,
}

pub fn builtin_plugins() -> Vec<BuiltinPluginSpec> {
    vec![
        BuiltinPluginSpec {
            id: "batch-url-opener",
            entry_file: "main.py",
            manifest_json: json!({
                "id": "batch-url-opener",
                "name": "Mở URL hàng loạt",
                "description": "Mở danh sách URL (mỗi dòng 1 link) thành các tab mới trên các profile đã chọn.",
                "version": "1.0.0",
                "category": "browser",
                "runtime": "python",
                "entry": "main.py",
                "actions": [
                    {
                        "id": "open",
                        "label": "Mở danh sách URL",
                        "description": "Mở từng URL thành tab mới qua cổng CDP của trình duyệt đang chạy.",
                        "subcommand": null,
                        "uses_profile": true,
                        "profile_flag": "--profile",
                        "args": [
                            {
                                "name": "urls",
                                "flag": "--urls",
                                "label": "Danh sách URL (mỗi dòng 1 link)",
                                "kind": "textarea",
                                "required": true,
                                "default_value": "https://example.com",
                                "placeholder": "https://gmail.com\nhttps://youtube.com",
                                "options": [],
                                "help": "Tự động thêm https:// nếu thiếu giao thức."
                            },
                            {
                                "name": "delay_sec",
                                "flag": "--delay-sec",
                                "label": "Độ trễ giữa mỗi tab (giây)",
                                "kind": "number",
                                "required": false,
                                "default_value": "1.5",
                                "placeholder": "1.5",
                                "options": [],
                                "help": ""
                            },
                            {
                                "name": "close_after_sec",
                                "flag": "--close-after-sec",
                                "label": "Tự đóng tab sau (giây, 0 = giữ mở)",
                                "kind": "number",
                                "required": false,
                                "default_value": "0",
                                "placeholder": "0",
                                "options": [],
                                "help": "Nhập 0 để giữ nguyên các tab vừa mở."
                            }
                        ]
                    }
                ]
            })
            .to_string(),
            entry_code: BATCH_URL_OPENER_PY,
            readme_md: "# Mở URL hàng loạt\n\nPlugin độc lập dùng stdlib Python, mở nhiều URL thành tab mới trên các profile HBrowser đã chọn qua `HBROWSER_CDP_HTTP`.\n",
        },
        BuiltinPluginSpec {
            id: "proxy-ip-check",
            entry_file: "main.py",
            manifest_json: json!({
                "id": "proxy-ip-check",
                "name": "Kiểm tra IP & Proxy",
                "description": "Kiểm tra IP công khai, quốc gia, múi giờ, User-Agent thực tế của profile hoặc liệt kê tất cả proxy.",
                "version": "1.0.0",
                "category": "network",
                "runtime": "python",
                "entry": "main.py",
                "actions": [
                    {
                        "id": "check-profile",
                        "label": "Kiểm tra IP thực tế của Profile",
                        "description": "Lấy IP/quốc gia/múi giờ/UA qua trình duyệt đang mở (ưu tiên Playwright/Patchright, fallback HTTP).",
                        "subcommand": "check-profile",
                        "uses_profile": true,
                        "profile_flag": "--profile",
                        "args": []
                    },
                    {
                        "id": "list-proxies",
                        "label": "Liệt kê tất cả Proxy",
                        "description": "Gọi API HBrowser lấy danh sách proxy đang cấu hình và hiển thị dạng bảng.",
                        "subcommand": "list-proxies",
                        "uses_profile": false,
                        "profile_flag": null,
                        "args": []
                    }
                ]
            })
            .to_string(),
            entry_code: PROXY_IP_CHECK_PY,
            readme_md: "# Kiểm tra IP & Proxy\n\nKiểm tra IP công khai/quốc gia/múi giờ trực tiếp bên trong profile qua CDP hoặc liệt kê proxy qua Local API HBrowser.\n",
        },
        BuiltinPluginSpec {
            id: "cookie-backup",
            entry_file: "main.py",
            manifest_json: json!({
                "id": "cookie-backup",
                "name": "Backup & Export Cookies",
                "description": "Xuất cookies của từng profile hoặc toàn bộ profile ra file JSON để sao lưu nhanh.",
                "version": "1.0.0",
                "category": "utility",
                "runtime": "python",
                "entry": "main.py",
                "actions": [
                    {
                        "id": "backup-selected",
                        "label": "Backup cookies Profile đã chọn",
                        "description": "Xuất cookies của profile đang chọn ra thư mục sao lưu.",
                        "subcommand": "backup-selected",
                        "uses_profile": true,
                        "profile_flag": "--profile",
                        "args": [
                            {
                                "name": "out_dir",
                                "flag": "--out-dir",
                                "label": "Thư mục lưu backup",
                                "kind": "folder",
                                "required": false,
                                "default_value": "",
                                "placeholder": "Mặc định: portable-data/backups/cookies",
                                "options": [],
                                "help": "Để trống để lưu tự động vào portable-data/backups/cookies."
                            },
                            {
                                "name": "domain_filter",
                                "flag": "--domain-filter",
                                "label": "Lọc theo domain (tùy chọn)",
                                "kind": "text",
                                "required": false,
                                "default_value": "",
                                "placeholder": "google.com",
                                "options": [],
                                "help": "Chỉ giữ cookies chứa chuỗi domain này."
                            }
                        ]
                    },
                    {
                        "id": "backup-all",
                        "label": "Backup cookies TẤT CẢ Profile",
                        "description": "Xuất cookies của mọi profile vào thư mục theo ngày giờ.",
                        "subcommand": "backup-all",
                        "uses_profile": false,
                        "profile_flag": null,
                        "args": [
                            {
                                "name": "out_dir",
                                "flag": "--out-dir",
                                "label": "Thư mục lưu backup",
                                "kind": "folder",
                                "required": false,
                                "default_value": "",
                                "placeholder": "Mặc định: portable-data/backups/cookies",
                                "options": [],
                                "help": ""
                            },
                            {
                                "name": "domain_filter",
                                "flag": "--domain-filter",
                                "label": "Lọc theo domain (tùy chọn)",
                                "kind": "text",
                                "required": false,
                                "default_value": "",
                                "placeholder": "",
                                "options": [],
                                "help": ""
                            }
                        ]
                    }
                ]
            })
            .to_string(),
            entry_code: COOKIE_BACKUP_PY,
            readme_md: "# Backup & Export Cookies\n\nXuất cookies ra JSON qua Local API HBrowser (`GET /profiles/:id/cookies`). Mặc định lưu vào `portable-data/backups/cookies`.\n",
        },
        BuiltinPluginSpec {
            id: "gmail-account-scanner",
            entry_file: "main.py",
            manifest_json: json!({
                "id": "gmail-account-scanner",
                "name": "Quét Gmail & Cập nhật Hồ sơ",
                "description": "Tự mở Google Account / Gmail trên profile đang chạy để đọc email đăng nhập và lưu vào Hồ sơ Kênh.",
                "version": "1.0.0",
                "category": "account",
                "runtime": "python",
                "entry": "main.py",
                "actions": [
                    {
                        "id": "scan",
                        "label": "Quét địa chỉ Gmail",
                        "description": "Cần bật Mở sẵn CDP. Dùng Playwright/Patchright kết nối profile để phát hiện Gmail đã đăng nhập.",
                        "subcommand": null,
                        "uses_profile": true,
                        "profile_flag": "--profile",
                        "args": [
                            {
                                "name": "save_to_dossier",
                                "flag": "--save-to-dossier",
                                "label": "Tự lưu email vào Hồ sơ Kênh",
                                "kind": "boolean",
                                "required": false,
                                "default_value": "true",
                                "placeholder": "",
                                "options": [],
                                "help": "Cập nhật account_info.email qua API mà vẫn giữ nguyên các kênh và lịch sử cũ."
                            }
                        ]
                    }
                ]
            })
            .to_string(),
            entry_code: GMAIL_SCANNER_PY,
            readme_md: "# Quét Gmail & Cập nhật Hồ sơ\n\nKết nối tới trình duyệt qua `HBROWSER_CDP_WS` bằng Playwright/Patchright, mở `myaccount.google.com` để phát hiện địa chỉ email đang đăng nhập và tùy chọn cập nhật vào `account_info.email` qua Local API HBrowser.\n",
        },
        BuiltinPluginSpec {
            id: "profile-health-audit",
            entry_file: "main.py",
            manifest_json: json!({
                "id": "profile-health-audit",
                "name": "Kiểm tra sức khỏe Profile",
                "description": "Thống kê tổng số profile, profile đang mở, thiếu proxy, thiếu email Hồ sơ Kênh và top 10 profile nặng ổ cứng nhất.",
                "version": "1.0.0",
                "category": "utility",
                "runtime": "python",
                "entry": "main.py",
                "actions": [
                    {
                        "id": "audit",
                        "label": "Chạy kiểm tra toàn bộ",
                        "description": "Gọi API HBrowser và quét dung lượng thư mục user-data trên ổ đĩa.",
                        "subcommand": null,
                        "uses_profile": false,
                        "profile_flag": null,
                        "args": [
                            {
                                "name": "top_n",
                                "flag": "--top-n",
                                "label": "Số profile nặng nhất cần liệt kê",
                                "kind": "number",
                                "required": false,
                                "default_value": "10",
                                "placeholder": "10",
                                "options": [],
                                "help": ""
                            }
                        ]
                    }
                ]
            })
            .to_string(),
            entry_code: PROFILE_HEALTH_AUDIT_PY,
            readme_md: "# Kiểm tra sức khỏe Profile\n\nBáo cáo nhanh trạng thái profile qua Local API HBrowser và đo dung lượng thực tế trong `portable-data/user-data/`.\n",
        },
    ]
}

/// Write built-in plugins into `plugins_dir`.
/// - When `force` is false: only seeds built-ins not yet recorded in `seeded_builtins`
///   (so a user who deliberately deleted a built-in won't have it forced back on refresh).
/// - When `force` is true: restores any missing built-in folder without overwriting existing ones.
pub fn ensure_builtins_seeded(plugins_dir: &Path, seeded: &mut HashSet<String>, force: bool) -> usize {
    let mut written = 0usize;
    for spec in builtin_plugins() {
        let dir = plugins_dir.join(spec.id);
        let already_seeded = seeded.contains(spec.id);
        if !force && already_seeded {
            continue;
        }
        if dir.is_dir() {
            seeded.insert(spec.id.to_string());
            continue;
        }
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let ok = fs::write(dir.join("manifest.json"), &spec.manifest_json).is_ok()
            && fs::write(dir.join(spec.entry_file), spec.entry_code).is_ok()
            && fs::write(dir.join("README.md"), spec.readme_md).is_ok();
        if ok {
            seeded.insert(spec.id.to_string());
            written += 1;
        }
    }
    written
}

const BATCH_URL_OPENER_PY: &str = r#"import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request


def normalize_url(raw: str) -> str:
    u = raw.strip()
    if not u:
        return ""
    if "://" not in u:
        u = "https://" + u
    return u


def cdp_request(base: str, method: str, path: str):
    url = base.rstrip("/") + path
    req = urllib.request.Request(url, method=method)
    with urllib.request.urlopen(req, timeout=15) as r:
        body = r.read().decode("utf-8", errors="replace")
        return r.status, body


def get_cdp_http() -> str:
    direct = os.environ.get("HBROWSER_CDP_HTTP", "").strip()
    if direct:
        return direct.rstrip("/")
    ws = os.environ.get("HBROWSER_CDP_WS", "").strip()
    if ws.startswith("ws://"):
        rest = ws[5:]
        host_port = rest.split("/", 1)[0]
        return f"http://{host_port}"
    return ""


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--profile", default="")
    parser.add_argument("--urls", required=True)
    parser.add_argument("--delay-sec", type=float, default=1.5)
    parser.add_argument("--close-after-sec", type=float, default=0.0)
    args = parser.parse_args()

    cdp_http = get_cdp_http()
    if not cdp_http:
        print("LOI: Khong co HBROWSER_CDP_HTTP / HBROWSER_CDP_WS. Hay bat 'Mo san CDP' khi chay plugin.", file=sys.stderr)
        sys.exit(1)

    urls = [normalize_url(line) for line in args.urls.replace(",", "\n").splitlines()]
    urls = [u for u in urls if u]
    if not urls:
        print("LOI: Khong co URL hop le nao.", file=sys.stderr)
        sys.exit(1)

    print(f"Profile: {args.profile or os.environ.get('HBROWSER_PROFILE_NAME', '(default)')}")
    print(f"CDP: {cdp_http} | Tong URL: {len(urls)}")

    opened_ids = []
    for idx, u in enumerate(urls, 1):
        encoded = urllib.parse.quote(u, safe="")
        try:
            st, body = cdp_request(cdp_http, "PUT", f"/json/new?{encoded}")
            info = json.loads(body) if body.strip().startswith("{") else {}
            tid = info.get("id", "")
            if tid:
                opened_ids.append(tid)
            print(f"[{idx}/{len(urls)}] OK ({st}): {u}")
        except urllib.error.HTTPError as e:
            try:
                st, body = cdp_request(cdp_http, "GET", f"/json/new?{encoded}")
                print(f"[{idx}/{len(urls)}] OK via GET ({st}): {u}")
            except Exception as e2:
                print(f"[{idx}/{len(urls)}] ERR {u}: {e2}", file=sys.stderr)
        except Exception as e:
            print(f"[{idx}/{len(urls)}] ERR {u}: {e}", file=sys.stderr)

        if idx < len(urls) and args.delay_sec > 0:
            time.sleep(args.delay_sec)

    if args.close_after_sec > 0 and opened_ids:
        print(f"Cho {args.close_after_sec}s roi dong {len(opened_ids)} tab...")
        time.sleep(args.close_after_sec)
        for tid in opened_ids:
            try:
                cdp_request(cdp_http, "GET", f"/json/close/{tid}")
            except Exception as e:
                print(f"Khong dong duoc tab {tid}: {e}", file=sys.stderr)
        print("Da dong cac tab vua mo.")

    print("Hoan tat mo URL hang loat.")


if __name__ == "__main__":
    main()
"#;

const PROXY_IP_CHECK_PY: &str = r#"import argparse
import json
import os
import sys
import urllib.request


def api_get(path: str):
    base = os.environ.get("HBROWSER_API_URL", "http://127.0.0.1:40326").rstrip("/")
    token = os.environ.get("HBROWSER_API_TOKEN", "")
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(f"{base}{path}", headers=headers)
    with urllib.request.urlopen(req, timeout=15) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def cmd_list_proxies():
    proxies = api_get("/proxies")
    if not proxies:
        print("Chua co proxy nao duoc cau hinh trong HBrowser.")
        return
    print(f"Tong cong: {len(proxies)} proxy")
    print("-" * 80)
    print(f"{'TEN':<24} {'LOAI':<8} {'HOST:PORT':<28} {'GHI CHU'}")
    print("-" * 80)
    for p in proxies:
        name = str(p.get("name", ""))[:23]
        kind = str(p.get("kind", ""))[:7]
        hp = f"{p.get('host', '')}:{p.get('port', '')}"[:27]
        note = str(p.get("country", "") or p.get("notes", "") or "")
        print(f"{name:<24} {kind:<8} {hp:<28} {note}")


def cmd_check_profile(profile_label: str):
    ws = os.environ.get("HBROWSER_CDP_WS", "").strip()
    if not ws:
        print("LOI: Khong co HBROWSER_CDP_WS. Hay bat 'Mo san CDP' khi chay plugin.", file=sys.stderr)
        sys.exit(1)

    try:
        try:
            from patchright.sync_api import sync_playwright
        except ImportError:
            from playwright.sync_api import sync_playwright
    except ImportError:
        print("Canh bao: Khong co Playwright/Patchright trong Python hien tai -> chuyen sang kiem tra HTTP truc tiep (khong qua proxy profile).")
        with urllib.request.urlopen("https://ipwho.is/", timeout=15) as r:
            data = json.loads(r.read().decode("utf-8"))
        print(json.dumps({
            "mode": "host-direct-fallback",
            "ip": data.get("ip"),
            "country": data.get("country"),
            "city": data.get("city"),
            "timezone": (data.get("timezone") or {}).get("id"),
        }, ensure_ascii=False, indent=2))
        return

    with sync_playwright() as p:
        browser = p.chromium.connect_over_cdp(ws)
        ctx = browser.contexts[0] if browser.contexts else browser.new_context()
        page = ctx.new_page()
        try:
            ua = page.evaluate("navigator.userAgent")
            tz = page.evaluate("Intl.DateTimeFormat().resolvedOptions().timeZone")
            try:
                page.goto("https://ipwho.is/", wait_until="domcontentloaded", timeout=20000)
                raw = page.inner_text("body")
                data = json.loads(raw)
                result = {
                    "profile": profile_label,
                    "ip": data.get("ip"),
                    "country": data.get("country"),
                    "country_code": data.get("country_code"),
                    "city": data.get("city"),
                    "isp": (data.get("connection") or {}).get("isp"),
                    "ip_timezone": (data.get("timezone") or {}).get("id"),
                    "browser_timezone": tz,
                    "user_agent": ua,
                }
            except Exception:
                page.goto("https://api.ipify.org?format=json", wait_until="domcontentloaded", timeout=15000)
                data = json.loads(page.inner_text("body"))
                result = {
                    "profile": profile_label,
                    "ip": data.get("ip"),
                    "browser_timezone": tz,
                    "user_agent": ua,
                }
            print(json.dumps(result, ensure_ascii=False, indent=2))
        finally:
            try:
                page.close()
            except Exception:
                pass


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_chk = sub.add_parser("check-profile")
    p_chk.add_argument("--profile", default="")
    sub.add_parser("list-proxies")
    args = parser.parse_args()

    if args.cmd == "list-proxies":
        cmd_list_proxies()
    elif args.cmd == "check-profile":
        cmd_check_profile(args.profile or os.environ.get("HBROWSER_PROFILE_NAME", ""))


if __name__ == "__main__":
    main()
"#;

const COOKIE_BACKUP_PY: &str = r#"import argparse
import datetime
import json
import os
import re
import sys
import urllib.error
import urllib.request


def api_get(path: str):
    base = os.environ.get("HBROWSER_API_URL", "http://127.0.0.1:40326").rstrip("/")
    token = os.environ.get("HBROWSER_API_TOKEN", "")
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(f"{base}{path}", headers=headers)
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def safe_filename(name: str) -> str:
    s = re.sub(r'[<>:"/\\|?*\x00-\x1f]+', "_", name.strip())
    s = s.strip(" .")
    return s or "profile"


def default_out_dir() -> str:
    data_dir = os.environ.get("HBROWSER_DATA_DIR", "").strip()
    if data_dir:
        return os.path.join(data_dir, "backups", "cookies")
    return os.path.join(os.getcwd(), "backups", "cookies")


def export_one(profile_id: str, profile_name: str, out_dir: str, domain_filter: str, stamp: str):
    os.makedirs(out_dir, exist_ok=True)
    data = api_get(f"/profiles/{profile_id}/cookies")
    cookies = data.get("cookies", []) if isinstance(data, dict) else []
    if domain_filter:
        f = domain_filter.lower()
        cookies = [c for c in cookies if f in str(c.get("domain", "") or c.get("host_key", "")).lower()]
    fname = f"{safe_filename(profile_name)}_{stamp}.json"
    fpath = os.path.join(out_dir, fname)
    with open(fpath, "w", encoding="utf-8") as fh:
        json.dump(cookies, fh, ensure_ascii=False, indent=2)
    print(f"OK | {profile_name} ({profile_id}): {len(cookies)} cookies -> {fpath}")


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_sel = sub.add_parser("backup-selected")
    p_sel.add_argument("--profile", default="")
    p_sel.add_argument("--out-dir", default="")
    p_sel.add_argument("--domain-filter", default="")
    p_all = sub.add_parser("backup-all")
    p_all.add_argument("--out-dir", default="")
    p_all.add_argument("--domain-filter", default="")
    args = parser.parse_args()

    stamp = datetime.datetime.now().strftime("%Y-%m-%d_%H%M%S")
    base_out = args.out_dir.strip() or default_out_dir()

    if args.cmd == "backup-selected":
        pid = os.environ.get("HBROWSER_PROFILE_ID", "").strip()
        pname = os.environ.get("HBROWSER_PROFILE_NAME", "").strip() or args.profile
        if not pid:
            print("LOI: Hay chon it nhat 1 profile.", file=sys.stderr)
            sys.exit(1)
        try:
            export_one(pid, pname, base_out, args.domain_filter.strip(), stamp)
        except Exception as e:
            print(f"ERR | {pname}: {e}", file=sys.stderr)
            sys.exit(1)
    else:
        profiles = api_get("/profiles")
        target_dir = os.path.join(base_out, stamp)
        print(f"Bat dau backup {len(profiles)} profile -> {target_dir}")
        ok = 0
        fail = 0
        for p in profiles:
            pid = p.get("id", "")
            pname = p.get("name", pid)
            if p.get("protected"):
                print(f"SKIP | {pname}: profile dang khoa mat khau")
                continue
            try:
                export_one(pid, pname, target_dir, args.domain_filter.strip(), stamp)
                ok += 1
            except urllib.error.HTTPError as e:
                print(f"ERR | {pname}: HTTP {e.code}", file=sys.stderr)
                fail += 1
            except Exception as e:
                print(f"ERR | {pname}: {e}", file=sys.stderr)
                fail += 1
        print(f"Hoan tat: {ok} thanh cong, {fail} loi.")


if __name__ == "__main__":
    main()
"#;

const GMAIL_SCANNER_PY: &str = r#"import argparse
import json
import os
import re
import sys
import urllib.request

EMAIL_RE = re.compile(r"[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,}")


def api_req(method: str, path: str, payload=None):
    base = os.environ.get("HBROWSER_API_URL", "http://127.0.0.1:40326").rstrip("/")
    token = os.environ.get("HBROWSER_API_TOKEN", "")
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    body = None
    if payload is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(f"{base}{path}", data=body, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def filter_emails(texts):
    found = []
    seen = set()
    for t in texts:
        for m in EMAIL_RE.findall(t or ""):
            low = m.lower()
            if low.endswith((".png", ".jpg", ".js", ".css", ".svg", "sentry.io", "example.com")):
                continue
            if low not in seen:
                seen.add(low)
                found.append(m)
    # Prioritize gmail.com addresses
    found.sort(key=lambda e: (0 if e.lower().endswith("@gmail.com") else 1, e.lower()))
    return found


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--profile", default="")
    parser.add_argument("--save-to-dossier", action="store_true")
    args = parser.parse_args()

    ws = os.environ.get("HBROWSER_CDP_WS", "").strip()
    pid = os.environ.get("HBROWSER_PROFILE_ID", "").strip()
    pname = os.environ.get("HBROWSER_PROFILE_NAME", "").strip() or args.profile
    if not ws:
        print("LOI: Khong co HBROWSER_CDP_WS. Hay bat 'Mo san CDP' khi chay plugin.", file=sys.stderr)
        sys.exit(1)

    try:
        try:
            from patchright.sync_api import sync_playwright
        except ImportError:
            from playwright.sync_api import sync_playwright
    except ImportError:
        print("LOI: Khong tim thay Playwright/Patchright trong Python hien tai.", file=sys.stderr)
        sys.exit(1)

    print(f"Dang quet tai khoan Google tren profile: {pname} ({pid})")
    emails = []
    with sync_playwright() as p:
        browser = p.chromium.connect_over_cdp(ws)
        ctx = browser.contexts[0] if browser.contexts else browser.new_context()
        page = ctx.new_page()
        try:
            for url in ("https://myaccount.google.com/", "https://mail.google.com/mail/u/0/"):
                try:
                    page.goto(url, wait_until="domcontentloaded", timeout=25000)
                    page.wait_for_timeout(2000)
                    title = page.title()
                    body_text = page.evaluate("() => document.body ? document.body.innerText : ''")
                    aria = page.evaluate(
                        "() => Array.from(document.querySelectorAll('[aria-label],[data-email],[data-identifier]'))"
                        ".map(el => [el.getAttribute('aria-label'), el.getAttribute('data-email'), el.getAttribute('data-identifier')].join(' '))"
                        ".join(' ')"
                    )
                    emails = filter_emails([title, aria, body_text])
                    if emails:
                        print(f"Phat hien tu {url}: {', '.join(emails[:5])}")
                        break
                    else:
                        print(f"Chua thay email tai {url} (title: {title})")
                except Exception as e:
                    print(f"Khong doc duoc {url}: {e}", file=sys.stderr)
        finally:
            try:
                page.close()
            except Exception:
                pass

    if not emails:
        print("Khong tim thay tai khoan Gmail dang dang nhap tren profile nay.")
        return

    primary = emails[0]
    print(f"Email chinh duoc chon: {primary}")

    if args.save_to_dossier and pid:
        try:
            profiles = api_req("GET", "/profiles")
            cur = next((x for x in profiles if x.get("id") == pid), None)
            existing = (cur.get("account_info") if isinstance(cur, dict) else None) or {}
            updated = dict(existing)
            updated["email"] = primary
            # Keep existing channels, facebook_account, notes, history intact.
            updated.setdefault("facebook_account", "")
            updated.setdefault("notes", "")
            updated.setdefault("channels", [])
            api_req("PATCH", f"/profiles/{pid}", {"account_info": updated})
            print(f"Da cap nhat account_info.email = '{primary}' cho profile {pname}.")
        except Exception as e:
            print(f"Khong cap nhat duoc Ho so Kenh: {e}", file=sys.stderr)


if __name__ == "__main__":
    main()
"#;

const PROFILE_HEALTH_AUDIT_PY: &str = r#"import argparse
import json
import os
import urllib.request


def api_get(path: str):
    base = os.environ.get("HBROWSER_API_URL", "http://127.0.0.1:40326").rstrip("/")
    token = os.environ.get("HBROWSER_API_TOKEN", "")
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(f"{base}{path}", headers=headers)
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def dir_size_bytes(path: str) -> int:
    total = 0
    if not os.path.isdir(path):
        return 0
    for root, _dirs, files in os.walk(path):
        for fn in files:
            try:
                total += os.path.getsize(os.path.join(root, fn))
            except OSError:
                pass
    return total


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--top-n", type=int, default=10)
    args = parser.parse_args()

    profiles = api_get("/profiles")
    running = api_get("/running")
    proxies = api_get("/proxies")
    data_dir = os.environ.get("HBROWSER_DATA_DIR", "").strip()
    udd_root = os.path.join(data_dir, "user-data") if data_dir else ""

    no_proxy = []
    no_email = []
    sizes = []
    total_bytes = 0

    for p in profiles:
        pid = p.get("id", "")
        pname = p.get("name", pid)
        if not p.get("proxy_id"):
            no_proxy.append(pname)
        info = p.get("account_info") or {}
        if not str(info.get("email", "")).strip():
            no_email.append(pname)
        if udd_root and pid:
            sz = dir_size_bytes(os.path.join(udd_root, pid))
            total_bytes += sz
            sizes.append((sz, pname, pid))

    sizes.sort(reverse=True)

    print("=== BAO CAO SUC KHOE PROFILE HBROWSER ===")
    print(f"Tong profile:      {len(profiles)}")
    print(f"Dang mo:           {len(running)}")
    print(f"Tong proxy:        {len(proxies)}")
    print(f"Thieu proxy:       {len(no_proxy)}")
    print(f"Thieu Gmail/Email: {len(no_email)}")
    if udd_root:
        print(f"Tong user-data:    {total_bytes / (1024 ** 3):.2f} GB ({udd_root})")

    if no_proxy:
        print("\nProfile chua gan Proxy:")
        print("  - " + ", ".join(no_proxy[:20]) + (f" (+{len(no_proxy) - 20} nua)" if len(no_proxy) > 20 else ""))

    if no_email:
        print("\nProfile chua co Email trong Ho so Kenh:")
        print("  - " + ", ".join(no_email[:20]) + (f" (+{len(no_email) - 20} nua)" if len(no_email) > 20 else ""))

    if sizes:
        top_n = max(1, args.top_n)
        print(f"\nTop {min(top_n, len(sizes))} profile nang nhat:")
        for idx, (sz, pname, pid) in enumerate(sizes[:top_n], 1):
            print(f"  {idx:>2}. {pname:<30} {sz / (1024 ** 2):>8.1f} MB  ({pid})")


if __name__ == "__main__":
    main()
"#;
