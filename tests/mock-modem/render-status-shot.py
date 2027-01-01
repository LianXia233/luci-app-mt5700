# -*- coding: utf-8 -*-
"""
状态页优化效果截图：用真实前端代码（mt5700.js / rpc.js / ui.js /
network_status.js / mt5700.css / global.css / md3.css）配合 mock RPC
渲染出可直接查看的截图，覆盖本次四项优化的可见结果：

  1. status-flight-mode.png     飞行模式（CFUN=0）：飞机图标、指标占位、
                                药丸「飞行模式」、hero 徽标「飞行模式」；
  2. status-no-modem.png        无模组：红色提示条、卡片占位、药丸
                                「未检测到模组」、hero 徽标「未检测到模组」；
  3. status-online.png          正常在线：药丸「已连接」，页面数据完整；
  4. status-long-notice-degraded.png  后端未应答：长降级提示条完整换行显示
                                （不被截断、可滚动、带复制/关闭按钮）；
  5. status-long-toast.png      长错误 toast：多行完整可读、不截断、
                                带复制/关闭按钮；
  6. status-net-pill-states.png 药丸 6 种状态对比（已连接 / 未驻网 /
                                注册被拒 / 飞行模式 / 未检测到模组 / 检测中）。

做法：本地不依赖 LuCI 服务器 —— Playwright 拦截请求，直接从仓库
htdocs 目录读取真实模块与样式；以最小 L/E/Ui 桩承接 LuCI 全局，
RPC 层返回场景化 mock 数据，足以驱动真实页面的状态机与 DOM 更新。

依赖：
    pip install playwright pillow
    playwright install chromium

用法：
    python tests/mock-modem/render-status-shot.py [输出目录]
    默认输出到系统临时目录（<tmp>/mt5700-status-shots），不写入仓库；
    截图仅用于 PR / 文档展示，不提交到版本库。
"""

import json
import mimetypes
import pathlib
import sys
import tempfile
from urllib.parse import urlparse

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[2]
HTDOCS = ROOT / "htdocs"
OUT_DIR = (pathlib.Path(sys.argv[1]) if len(sys.argv) > 1
           else pathlib.Path(tempfile.gettempdir()) / "mt5700-status-shots")

OFFLINE_ERR = "未检测到模组：USB 模组未连接，或 AT 通道正在重连"
LONG_DEGRADED = (
    "Rust 后端未在预期时间内应答（ucode 桥接层 15s 硬超时，cause=no-reply）。"
    "可能原因：后端进程未启动或已崩溃、rpcd 插件加载失败、ubus 对象 mt5700d 未注册、"
    "或 AT 串口被其他进程占用导致后端线程阻塞。\n"
    "排查建议：ssh 登录路由器执行 /etc/init.d/mt5700d status 查看服务状态；"
    "执行 logread -e mt5700d | tail -n 30 查看后端日志；"
    "执行 ubus list | grep mt5700 确认 ubus 对象已注册。"
)

TOAST_TEXT = (
    "推送发送失败：POST https://api.example.com/v2/notify/send 返回 HTTP 500（请求 ID req_7f3a9c2e-51b8-4d0a-9e61-2b4f0c8d7a15）。\n"
    '响应体：{"code":"UPSTREAM_UNAVAILABLE","message":"推送网关暂时不可用，请稍后重试；若持续失败请检查 QQ Bot 的 app_id / app_secret 是否已过期，并确认路由器系统时间与 NTP 同步（当前 RTC 时间偏差超过 300 秒会导致签名校验失败）。"}\n'
    "排查建议：\n"
    "1. 在「模组设置 → 通知设置」中点击「测试通知通道」确认凭据有效；\n"
    "2. 执行 logread -e mt5700d | tail -n 50 查看推送线程日志；\n"
    "3. 检查防火墙是否放行 443 出站；\n"
    "4. 若使用自建反代，请确认反代未改写 X-Signature 请求头。\n"
    "该消息将在 20 秒后自动关闭，可点击右上角「复制」保存完整报错内容。"
)

MOCK_JS = r"""
window.__OFFLINE_ERR = %s;
window.__LONG_DEGRADED = %s;

(function () {
  var sc = window.__SCENARIO || 'online';
  var base = Date.now();
  function ok(data) { return { success: true, data: data, at_ms: Date.now(), error: null }; }
  function err(e) { return { success: false, data: '', error: e || 'ERROR', at_ms: Date.now() }; }
  var IM = 0x0A, DB = 0x1D, B6 = 0xB6;
  var hex = function (n) { var s = n.toString(16).toUpperCase(); while (s.length < 8) s = '0' + s; return s; };
  var IP4 = hex((10 << 24) | (29 << 16) | (182 << 8) | 29);
  var GW4 = hex((10 << 24) | (29 << 16) | (182 << 8) | 1);

  function atResp(cmd) {
    if (sc === 'degraded') return err('后端未就绪');
    if (sc === 'offline') return { success: false, data: '', error: window.__OFFLINE_ERR, cause: 'modem-offline', at_ms: Date.now() };
    var flight = (sc === 'flight');
    if (cmd === 'AT+CFUN?') return ok('+CFUN: ' + (flight ? 0 : 1) + '\r\nOK');
    if (flight) return err('ERROR');
    var C = cmd;
    if (C === 'ATI') return ok('Manufacturer: MTK\r\nModel: MT5700M\r\nRevision: MT5700M_CN_A0_V002\r\nIMEI: 862234051234567\r\nOK');
    if (C === 'AT+CGSN') return ok('862234051234567\r\nOK');
    if (C === 'AT+CGMM') return ok('MT5700M\r\nOK');
    if (C === 'AT+CGMR') return ok('MT5700M_CN_A0_V002\r\nOK');
    if (C === 'AT+CPIN?') return ok('+CPIN: READY\r\nOK');
    if (C === 'AT+CIMI') return ok('460011234567890\r\nOK');
    if (C === 'AT^ICCID?') return ok('^ICCID: 89860121800123456789\r\nOK');
    if (C === 'AT+COPS?') return ok((sc === 'noservice' ? '+COPS: 0' : '+COPS: 0,0,"CHN-UNICOM",7') + '\r\nOK');
    if (C === 'AT^EONS=2' && sc === 'noservice') return err('ERROR');
    var regStat = sc === 'denied' ? 3 : (sc === 'noservice' ? 0 : 5);
    if (C === 'AT+CREG?') return ok((sc === 'online' ? '+CREG: 0,1' : '+CREG: 0,' + regStat) + '\r\nOK');
    if (C === 'AT+CGREG?') return ok('+CGREG: 0,' + regStat + '\r\nOK');
    if (C === 'AT+C5GREG?') return ok('+C5GREG: 0,' + regStat + '\r\nOK');
    if (C === 'AT+CEREG?') return ok('+CEREG: 0,' + regStat + '\r\nOK');
    if (C === 'AT^EONS=2') return ok('^EONS: 1,"中国联通","CHN-UNICOM"\r\nOK');
    if (C === 'AT+CSQ?') return ok('+CSQ: 25,99\r\nOK');
    var noSvc = (sc === 'noservice' || sc === 'denied');
    if (C === 'AT^HCSQ?') return noSvc ? err('ERROR') : ok('^HCSQ: 0,0,0,0,17,45,25,10,14\r\nOK');
    if (C === 'AT^MONSC' || C === 'AT^MONSC?') return noSvc ? err('ERROR') : ok('^MONSC: NR,460,01,501234,1,C1A2B3C,80,12345,-65,-10,28\r\nOK');
    if (C === 'AT^HFREQINFO?') return noSvc ? err('ERROR') : ok('^HFREQINFO: 0,7,41,513000,2565000,100000,0,0,0\r\nOK');
    if (C === 'AT^MONSSC') return noSvc ? err('ERROR') : ok('^MONSSC: "NR",2360,86,-70,-10,15,0\r\nOK');
    if (C === 'AT^CASCELLINFO?') return noSvc ? err('ERROR') : ok('^CASCELLINFO: 0,120,-75,-95,-12,3,1650,1750,16500,17500,3,3\r\nOK');
    if (C === 'AT^LENDC?') return noSvc ? err('ERROR') : ok('^LENDC: 0,1,10,0,0\r\nOK');
    if (C === 'AT^TXPOWER?') return ok('^TXPOWER: 0,15,23\r\nOK');
    if (C === 'AT^NTXPOWER?') return ok('^NTXPOWER: 0,1,20,23\r\nOK');
    if (C === 'AT+CGDCONT?') return noSvc ? err('ERROR') : ok('+CGDCONT: 1,"IPV4V6","3gnet","",0,0,0,0,1,1,1\r\n+CGDCONT: 5,"IPV4V6","ims","",0,0,0,0,1,1,1\r\nOK');
    if (C === 'AT+CGPADDR') return noSvc ? err('ERROR') : ok('+CGPADDR: 1,"10.10.1.2"\r\n+CGPADDR: 2,"2408:8400:8000:0:0:0:0:1"\r\nOK');
    if (C === 'AT^DHCP?') return noSvc ? err('ERROR') : ok('^DHCP: ' + IP4 + ',FFFFFF00,' + GW4 + ',C0A80101,08080808,01010101\r\nOK');
    if (C === 'AT^DSFLOWQRY') return ok('^DSFLOWQRY: 00001F40,0,0,0,0,0\r\nOK');
    if (C === 'AT^CHIPTEMP?') return ok('^CHIPTEMP: 368,364,362,365,360,360,380,400,380,400,360,370\r\nOK');
    if (C === 'AT^NRSSBID?') return noSvc ? err('ERROR') : ok('^NRSSBID: 513000,123456789,459,-85,15,12,0,-102,1,-96,2,-92,3,-86,4,-104,5,-100,6,-97,7,-93,0\r\nOK');
    if (C === 'AT^MCS=1' || C === 'AT^MCS=0') return ok('^MCS: ' + (C === 'AT^MCS=1' ? 'NR' : 'NR') + ',0,15,12,1\r\nOK');
    if (C === 'AT^TRANSMODE?') return err('ERROR');
    if (C === 'AT^SYSINFO?') return ok('^SYSINFO: 0,7,2,0\r\nOK');
    if (C === 'AT^C5GOPTION?') return ok('^C5GOPTION: 0,1,0\r\nOK');
    if (C === 'AT^SIMSQ?') return ok('^SIMSQ: 0,12\r\nOK');
    if (C === 'AT^CONNECT?') return ok('+CONNECT: 0\r\nOK');
    if (C === 'AT+CGACT?') return ok('+CGACT: 1,1\r\nOK');
    if (C === 'AT+CMEE?') return ok('+CMEE: 2\r\nOK');
    return ok('OK');
  }

  var nowSec = Math.floor(base / 1000);
  var usageBase = { total_rx: 25940000000, total_tx: 5450000000,
    start_ts: nowSec - 2 * 86400 - 1325 * 60, last_ts: nowSec, now_ts: nowSec,
    peak_rx: 20202500, peak_tx: 15247500, persist: 0, reset_day: 1, time_source: 'ntp' };

  function mockRpc(opts, args) {
    var m = opts.method;
    if (opts.object === 'file') {
      if (m === 'read') return Promise.resolve({ code: 0, data: '' });
      if (m === 'write') return Promise.resolve({ code: 0 });
      return Promise.resolve({});
    }
    if (m === 'events') {
      if (sc === 'degraded') return Promise.resolve({ success: false, cause: 'no-reply', error: window.__LONG_DEGRADED });
      return Promise.resolve({ seq: 0, events: [], modem_connected: sc !== 'offline' });
    }
    if (m === 'at') {
      return Promise.resolve(atResp(args[0]));
    }
    if (m === 'batch') {
      if (sc === 'degraded') return Promise.resolve({ success: false, cause: 'no-reply', error: window.__LONG_DEGRADED });
      if (sc === 'offline') return Promise.resolve({ success: false, cause: 'modem-offline', error: window.__OFFLINE_ERR });
      var cmds = args[0] || [];
      return Promise.resolve({ success: true, items: cmds.map(function (c) {
        var r = atResp(c); r.cmd = c; return r;
      }) });
    }
    if (m === 'netrate') {
      if (sc === 'offline' || sc === 'flight' || sc === 'degraded') return Promise.resolve({ success: true, device: '', rx_bytes: 0, tx_bytes: 0 });
      var n = (window.__nr = (window.__nr || 0) + 1);
      return Promise.resolve({ success: true, device: 'wwan0', rx_bytes: 120000000 + n * 1250000, tx_bytes: 40000000 + n * 620000 });
    }
    if (m === 'usage') return Promise.resolve(Object.assign({ success: true }, usageBase));
    if (m === 'usage_ctl') return Promise.resolve(Object.assign({ success: true }, usageBase));
    if (m === 'usb') return Promise.resolve({ success: true, speed_mbps: 5000, product: 'MT5700M', version: '1.0' });
    if (m === 'sms') return Promise.resolve({ success: false, error: '未检测到模组' });
    if (m === 'lock_freq') return Promise.resolve({ success: false, error: '未检测到模组', cause: 'modem-offline' });
    return Promise.resolve({});
  }

  window.__mockRpc = function (opts, args) {
    return mockRpc(opts, args);
  };
})();
"""

SHIM_JS = r"""
// ---------- 最小 LuCI 环境 ----------
function E(tag, attrs, children) {
  var el = document.createElement(tag);
  if (attrs) {
    Object.keys(attrs).forEach(function (k) {
      if (k === 'class' || k === 'className') el.className = attrs[k];
      else if (k === 'style') {
        if (typeof attrs[k] === 'string') el.style.cssText = attrs[k];
        else Object.keys(attrs[k]).forEach(function (p) { el.style[p] = attrs[k][p]; });
      } else if (k === 'html') el.innerHTML = attrs[k];
      else if (k.indexOf('on') === 0 && typeof attrs[k] === 'function') el.addEventListener(k.substring(2).toLowerCase(), attrs[k]);
      else if (attrs[k] !== null && attrs[k] !== undefined && attrs[k] !== false) el.setAttribute(k, attrs[k]);
    });
  }
  if (children != null) {
    if (Array.isArray(children)) children.forEach(function (c) {
      if (c == null || c === false) return;
      if (typeof c === 'object' && c.nodeType) el.appendChild(c);
      else el.appendChild(document.createTextNode(String(c)));
    });
    else if (typeof children === 'object' && children.nodeType) el.appendChild(children);
    else el.textContent = String(children);
  }
  return el;
}
window.E = E;

function makeClass(proto) {
  function C() { if (this.init) this.init.apply(this, arguments); }
  C.prototype = (typeof proto === 'function') ? proto.prototype : Object.assign(Object.create(Object.prototype), proto);
  C.prototype.constructor = C;
  C.extend = function (p) { return makeClass(Object.assign(Object.create(C.prototype), p)); };
  return C;
}
window.L = {
  env: { resource_version: '0' },
  Class: { extend: function (proto) { return makeClass(proto); } },
  view: { extend: function (o) { return o; } },
  rpc: {
    declare: function (opts) {
      return function () {
        var args = Array.prototype.slice.call(arguments);
        return window.__mockRpc(opts, args);
      };
    }
  },
  uci: {
    load: function () { return Promise.resolve(); },
    unload: function () {},
    get: function (pkg, sec, opt) {
      if (opt === 'ui_mode') return 'normal';
      if (opt === 'wallpaper_enabled') return '1';
      return '';
    },
    set: function () { return Promise.resolve(); },
    save: function () { return Promise.resolve(); },
    changes: function () { return {}; },
    apply: function () { return Promise.resolve(); }
  },
  resolveDefault: function (p) { return Promise.resolve(p); },
  fs: { exec: function () { return Promise.resolve(''); }, read: function () { return Promise.resolve(''); }, write: function () { return Promise.resolve(); } },
  hasView: function () { return true; },
  ui: { menu: { children: [] } }
};
window.requestAnimationFrame = window.requestAnimationFrame || function (cb) { return setTimeout(cb, 16); };
window.matchMedia = window.matchMedia || function () {
  return { matches: false, addListener: function () {}, removeListener: function () {}, addEventListener: function () {}, removeEventListener: function () {} };
};
"""

LOADER_JS = r"""
window.__loadError = null;
(async function boot() {
  try {
    var files = [
      'mt5700d/compat.js', 'mt5700d/theme.js', 'mt5700d/tabmenu.js', 'mt5700d/icons.js',
      'mt5700d/uimode.js', 'mt5700d/parse.js', 'mt5700d/mt5700.js', 'mt5700d/rpc.js', 'mt5700d/ui.js'
    ];
    for (var i = 0; i < files.length; i++) {
      await loadModule(files[i], false);
    }
    await loadModule('view/mt5700d/network_status.js', true);
    var view = window.__view;
    var page = view.render();
    var host = document.getElementById('maincontent');
    host.innerHTML = '';
    host.appendChild(page);
    window.__rendered = true;
  } catch (e) {
    window.__loadError = String(e && e.stack || e);
    console.error('BOOT ERROR', e);
  }
})();

async function loadModule(path, isView) {
  var resp = await fetch('/luci-static/resources/' + path + '?t=' + Date.now());
  if (!resp.ok) throw new Error('加载失败 ' + path + ' ' + resp.status);
  var code = await resp.text();
  code = code.split('\n').filter(function (l) { return !/^\s*'require /.test(l); }).join('\n');
  if (isView) {
    code = code.replace(/return L\.view\.extend\(/, 'window.__view = L.view.extend(');
  } else {
    code = code.replace(/\nreturn\s+[A-Za-z_$][\w$]*;\s*$/, '\n');
  }
  (0, eval)(code + '\n//# sourceURL=' + path);
}
"""

HTML = """<!DOCTYPE html>
<html lang="zh-CN" class="at-light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>MT5700 网络状态</title>
<style>
  html, body { margin: 0; padding: 0; }
  body { font-family: "Noto Sans CJK SC", "Noto Sans SC", "PingFang SC", "Microsoft YaHei", system-ui, sans-serif; }
  #maincontent { min-height: 100vh; padding: 14px 22px 22px; box-sizing: border-box; }
</style>
</head>
<body>
<div id="maincontent"></div>
<script>__SHIM__</script>
<script>__MOCK__</script>
<script>__LOADER__</script>
</body>
</html>
"""


def _html_bytes():
    body = (HTML.replace("__SHIM__", SHIM_JS)
                .replace("__MOCK__", MOCK_JS % (json.dumps(OFFLINE_ERR), json.dumps(LONG_DEGRADED)))
                .replace("__LOADER__", LOADER_JS))
    return body.encode("utf-8")


def _route(route):
    u = urlparse(route.request.url)
    if u.hostname == "luci.test":
        if u.path == "/":
            route.fulfill(status=200, body=_html_bytes(), content_type="text/html; charset=utf-8")
            return
        if u.path.startswith("/luci-static/"):
            fp = HTDOCS / u.path.lstrip("/")
            if fp.is_file():
                ctype = mimetypes.guess_type(str(fp))[0] or "application/octet-stream"
                route.fulfill(status=200, body=fp.read_bytes(), content_type=ctype)
                return
    route.abort()


def _open_scene(p, scenario, width, height, mobile=False):
    browser = p.chromium.launch()
    ctx_kwargs = {"viewport": {"width": width, "height": height},
                  "device_scale_factor": 2, "locale": "zh-CN"}
    if mobile:
        ctx_kwargs.update({"is_mobile": True, "has_touch": True})
    ctx = browser.new_context(**ctx_kwargs)
    ctx.add_init_script("window.__SCENARIO = " + json.dumps(scenario) + ";")
    page = ctx.new_page()
    page.route("**/*", _route)
    page.goto("http://luci.test/", wait_until="load")
    page.wait_for_function("window.__rendered === true || window.__loadError", timeout=20000)
    err = page.evaluate("window.__loadError")
    if err:
        ctx.close(); browser.close()
        raise RuntimeError("页面加载失败: " + str(err))
    return browser, ctx, page


def shoot(scenario, out_name, full_page=True, wait_ms=2600, width=1300, height=900,
          extra_js="", viewport_clip=True, mobile=False):
    out = OUT_DIR / out_name
    with sync_playwright() as p:
        browser, ctx, page = _open_scene(p, scenario, width, height, mobile=mobile)
        page.wait_for_timeout(wait_ms)
        if extra_js:
            page.evaluate(extra_js)
            page.wait_for_timeout(600)
        if full_page:
            page.screenshot(path=str(out), full_page=True)
        elif viewport_clip:
            page.screenshot(path=str(out), clip={"x": 0, "y": 0, "width": width, "height": min(height, 560)})
        else:
            page.screenshot(path=str(out))
        ctx.close(); browser.close()
    print("saved", out)


def shoot_pill_heads(sample_dir):
    """逐个场景截取网络状态卡片头部（标题 + 药丸），返回 [(key, png_path)]。"""
    outs = []
    with sync_playwright() as p:
        for sc in ("online", "noservice", "denied", "flight", "offline", "degraded"):
            browser, ctx, page = _open_scene(p, sc, 1300, 900)
            page.wait_for_timeout(2600)
            page.evaluate(
                "(() => { var pill = document.getElementById('net-status-pill');"
                " if (!pill) return; var head = pill.closest('.mt-card-head') || pill.parentNode;"
                " head.setAttribute('data-shot-id', 'pillhead'); })()"
            )
            fp = sample_dir / ("pill-" + sc + ".png")
            page.locator('[data-shot-id="pillhead"]').screenshot(path=str(fp))
            outs.append((sc, fp))
            ctx.close(); browser.close()
    return outs


def compose_pills(samples, out_path):
    try:
        from PIL import Image, ImageDraw, ImageFont
    except Exception as e:
        print("跳过药丸对比图（未安装 pillow）:", e)
        return
    font_regular = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
    font_bold = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"

    def font(size, bold=False):
        path = font_bold if bold else font_regular
        try:
            return ImageFont.truetype(path, size, index=2)
        except Exception:
            return ImageFont.load_default()

    rows = {
        "online": ("已连接", "已注册 + SIM 正常 + 射频开启", "#10b981"),
        "noservice": ("未驻网", "未注册（CEREG/C5GREG stat=0）", "#f59e0b"),
        "denied": ("注册被拒", "注册被拒绝（stat=3）", "#ef4444"),
        "flight": ("飞行模式", "AT+CFUN? = 0 或 4，射频关闭", "#64748b"),
        "offline": ("未检测到模组", "AT 通道不可用 / cause=modem-offline", "#ef4444"),
        "degraded": ("检测中...", "尚未拿到驻网与 SIM 结果", "#0ea5e9"),
    }
    order = ["online", "noservice", "denied", "flight", "offline", "degraded"]
    by_key = dict(samples)
    W, TITLE_H, ROW_H, GAP = 1240, 96, 78, 12
    H = TITLE_H + len(order) * (ROW_H + GAP) + 24
    img = Image.new("RGB", (W, H), "#f4f7fb")
    d = ImageDraw.Draw(img)
    d.text((28, 22), "网络状态卡片 · 状态药丸动态显示（6 种状态）", font=font(26, True), fill="#0f172a")
    d.text((28, 60), "药丸不再写死「已连接」：按 AT+CFUN? / SIM / 驻网状态 / 模组在线状态实时判定并切换配色",
           font=font(14), fill="#64748b")
    for i, key in enumerate(order):
        name, desc, color = rows[key]
        y = TITLE_H + i * (ROW_H + GAP)
        d.rounded_rectangle([24, y, W - 24, y + ROW_H], radius=14, fill="#ffffff", outline="#e2e8f0", width=1)
        d.ellipse([44, y + 26, 58, y + 40], fill=color)
        d.text((70, y + 14), name, font=font(20, True), fill="#0f172a")
        d.text((70, y + 45), desc, font=font(13), fill="#64748b")
        pill = Image.open(by_key[key]).convert("RGB")
        ph = 46
        pw = int(pill.width * ph / pill.height)
        pill = pill.resize((pw, ph), Image.LANCZOS)
        img.paste(pill, (W - 36 - pw, y + (ROW_H - ph) // 2))
    img.save(out_path)
    print("saved", out_path)


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    shoot("flight", "status-flight-mode.png")
    shoot("offline", "status-no-modem.png")
    shoot("online", "status-online.png")
    shoot("degraded", "status-long-notice-degraded.png", full_page=False, wait_ms=2800)
    shoot("online", "status-long-toast.png", full_page=False, wait_ms=2600,
          extra_js="window.Mt5700.toast(" + json.dumps(TOAST_TEXT) + ", 'error');")
    with tempfile.TemporaryDirectory(prefix="mt5700-pills-") as tmp:
        samples = shoot_pill_heads(pathlib.Path(tmp))
        compose_pills(samples, OUT_DIR / "status-net-pill-states.png")
    # 移动端（390x844，触摸设备）与 PC 共用同一套前端：验证通知/提示条不重叠、不截断
    shoot("flight", "status-mobile-flight.png", mobile=True, width=390, height=844)
    shoot("offline", "status-mobile-no-modem.png", mobile=True, width=390, height=844)
    shoot("degraded", "status-mobile-long-notice.png", full_page=False, viewport_clip=False,
          wait_ms=2800, mobile=True, width=390, height=844)
    shoot("online", "status-mobile-long-toast.png", full_page=False, viewport_clip=False,
          wait_ms=2600, mobile=True, width=390, height=844,
          extra_js="window.Mt5700.toast(" + json.dumps(TOAST_TEXT) + ", 'error');")
    shoot("offline", "status-mobile-no-modem-toast.png", full_page=False, viewport_clip=False,
          wait_ms=2600, mobile=True, width=390, height=844,
          extra_js="window.Mt5700.toast(" + json.dumps(TOAST_TEXT) + ", 'error');")


if __name__ == "__main__":
    main()
