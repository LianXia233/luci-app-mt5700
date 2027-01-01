'use strict';

(function () {
  /* ==========================================================================
     常量与壁纸配置（原壁纸 URL、主题/外观 localStorage 键名保持原样）
     ========================================================================== */
  var WALLPAPERS = [
    '',
    'https://files.seeusercontent.com/2026/10/31/aE1a/145952531_p1.jpg',
    'https://files.seeusercontent.com/2026/06/29/uu4H/bg1.jpg'
  ];
  var THEME_KEY = 'mt5700_pages_theme';
  var APPEARANCE_KEY = 'mt5700_pages_appearance_v1';
  var REL_CACHE_KEY = 'mt5700_rel_assets_cache_v2';
  var REL_CACHE_TTL = 15 * 60 * 1000;
  var REPO_WEB = 'https://github.com/LianXia233/luci-app-mt5700';
  var REPO_API = 'https://api.github.com/repos/LianXia233/luci-app-mt5700';
  var ACG2_PREFIX = 'https://gh.acg2.mom/';
  var FALLBACK_TAG = 'v2.4.9';

  // v2.4.9 Release 真实资产名与大小快照（语言包版本号由 LuCI 构建时间生成，各架构独立，禁止猜测拼接）
  var FALLBACK_NAMES = [
    ['ARCH-GUIDE.txt', 5991],
    ['SHA256SUMS', 3009],
    ['aarch64_cortex-a53-luci-app-mt5700-2.4.9-r1.apk', 3112643],
    ['aarch64_cortex-a53-luci-app-mt5700_2.4.9-r1_aarch64_cortex-a53.ipk', 3109282],
    ['aarch64_cortex-a53-luci-app-mt5700deck-2.4.9-r1.apk', 7122682],
    ['aarch64_cortex-a53-luci-app-mt5700deck_2.4.9-r1_aarch64_cortex-a53.ipk', 7124143],
    ['aarch64_cortex-a53-luci-i18n-mt5700-zh-cn-0.270101.72725.apk', 962],
    ['aarch64_cortex-a53-luci-i18n-mt5700-zh-cn_0.270101.72725_all.ipk', 1190],
    ['aarch64_cortex-a53-luci-i18n-mt5700deck-zh-cn-0.270101.72787.apk', 933],
    ['aarch64_cortex-a53-luci-i18n-mt5700deck-zh-cn_0.270101.72799_all.ipk', 1162],
    ['aarch64_generic-luci-app-mt5700-2.4.9-r1.apk', 3112641],
    ['aarch64_generic-luci-app-mt5700_2.4.9-r1_aarch64_generic.ipk', 3109264],
    ['aarch64_generic-luci-app-mt5700deck-2.4.9-r1.apk', 7122659],
    ['aarch64_generic-luci-app-mt5700deck_2.4.9-r1_aarch64_generic.ipk', 7124169],
    ['aarch64_generic-luci-i18n-mt5700-zh-cn-0.270101.72736.apk', 955],
    ['aarch64_generic-luci-i18n-mt5700-zh-cn_0.270101.72727_all.ipk', 1189],
    ['aarch64_generic-luci-i18n-mt5700deck-zh-cn-0.270101.72793.apk', 936],
    ['aarch64_generic-luci-i18n-mt5700deck-zh-cn_0.270101.72786_all.ipk', 1166],
    ['x86_64-luci-app-mt5700-2.4.9-r1.apk', 3218363],
    ['x86_64-luci-app-mt5700_2.4.9-r1_x86_64.ipk', 3222577],
    ['x86_64-luci-app-mt5700deck-2.4.9-r1.apk', 7230252],
    ['x86_64-luci-app-mt5700deck_2.4.9-r1_x86_64.ipk', 7237390],
    ['x86_64-luci-i18n-mt5700-zh-cn-0.270101.72745.apk', 952],
    ['x86_64-luci-i18n-mt5700-zh-cn_0.270101.72736_all.ipk', 1189],
    ['x86_64-luci-i18n-mt5700deck-zh-cn-0.270101.72804.apk', 935],
    ['x86_64-luci-i18n-mt5700deck-zh-cn_0.270101.72798_all.ipk', 1162]
  ];

  var FE_LABELS = {
    mt5700: { name: '标准前端', pkg: 'luci-app-mt5700', menu: '移动网络 → 5G 模组管理' },
    mt5700deck: { name: 'Deck 前端', pkg: 'luci-app-mt5700deck', menu: 'MT5700 控制台' }
  };
  var ARCHES = ['aarch64_cortex-a53', 'aarch64_generic', 'x86_64'];
  var ARCH_LABELS = {
    'aarch64_cortex-a53': 'Filogic MT798x（H5000M 等）',
    'aarch64_generic': 'armsr / iStoreOS 25.x 等',
    'x86_64': '软路由 / 虚拟机 / 工控机'
  };

  /* ==========================================================================
     通用工具
     ========================================================================== */
  var currentWp = 0;
  var currentChannel = 'direct';
  var lastFocused = null;

  function $(id) { return document.getElementById(id); }

  function escapeHtml(str) {
    return String(str == null ? '' : str).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function smoothBehavior() {
    return window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth';
  }

  function formatBytes(bytes) {
    if (typeof bytes !== 'number' || !isFinite(bytes) || bytes <= 0) return '';
    if (bytes < 1024) return bytes + ' B';
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB';
    return (bytes / (1024 * 1024)).toFixed(2) + ' MB';
  }

  var recentToasts = [];
  function showToast(msg) {
    var stack = $('toastStack');
    if (!stack) return;
    var now = Date.now();
    recentToasts = recentToasts.filter(function (t) { return now - t.time < 1600; });
    if (recentToasts.some(function (t) { return t.msg === msg; })) return;
    recentToasts.push({ msg: msg, time: now });

    while (stack.children.length >= 3) stack.removeChild(stack.firstChild);
    var el = document.createElement('div');
    el.className = 'toast-item';
    el.textContent = msg;
    stack.appendChild(el);
    setTimeout(function () { if (el.parentNode) el.parentNode.removeChild(el); }, 2600);
  }

  function copyText(text) {
    function fallback() {
      var ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.left = '-9999px';
      document.body.appendChild(ta);
      ta.select();
      var ok = false;
      try { ok = document.execCommand('copy'); } catch (e) { ok = false; }
      document.body.removeChild(ta);
      return ok;
    }
    if (navigator.clipboard && window.isSecureContext) {
      return navigator.clipboard.writeText(text).then(function () { return true; }).catch(function () { return fallback(); });
    }
    return Promise.resolve(fallback());
  }

  /* ==========================================================================
     1. 主题切换
     ========================================================================== */
  function applyTheme(dark, silent) {
    var html = document.documentElement;
    if (dark) html.classList.add('dark');
    else html.classList.remove('dark');
    if ($('themeToggleText')) $('themeToggleText').textContent = dark ? '浅色' : '夜间';
    if ($('themeToggleBtn')) $('themeToggleBtn').setAttribute('aria-label', dark ? '当前为夜间模式，点击切换日间模式' : '当前为日间模式，点击切换夜间模式');
    if ($('consoleThemeBtn')) $('consoleThemeBtn').textContent = dark ? '切回日间预览' : '夜间模式预览';
    try { localStorage.setItem(THEME_KEY, dark ? 'dark' : 'light'); } catch (e) {}
    if (!silent) showToast(dark ? '已切换至夜间模式' : '已切换至日间模式');
    drawSpeedChart();
  }

  function initTheme() {
    var saved = null;
    try { saved = localStorage.getItem(THEME_KEY); } catch (e) {}
    applyTheme(saved === 'dark', true);
    if ($('themeToggleBtn')) $('themeToggleBtn').addEventListener('click', function () {
      applyTheme(!document.documentElement.classList.contains('dark'));
    });
    if ($('consoleThemeBtn')) $('consoleThemeBtn').addEventListener('click', function () {
      applyTheme(!document.documentElement.classList.contains('dark'));
    });
  }

  /* ==========================================================================
     2. 壁纸与毛玻璃控制 + 纯享壁纸模式（保持原有交互逻辑）
     ========================================================================== */
  function readAppearance() {
    try { return JSON.parse(localStorage.getItem(APPEARANCE_KEY) || '{}') || {}; } catch (e) { return {}; }
  }
  function writeAppearance(patch) {
    try {
      var next = Object.assign({}, readAppearance(), patch);
      localStorage.setItem(APPEARANCE_KEY, JSON.stringify(next));
    } catch (e) {}
  }

  function setWallpaper(idx, persist) {
    if (idx !== 1 && idx !== 2) idx = 0;
    var url = WALLPAPERS[idx] || '';
    currentWp = idx;
    if (url) {
      document.documentElement.style.setProperty('--wallpaper-url', "url('" + url + "')");
      document.body.classList.add('has-wallpaper');
    } else {
      document.documentElement.style.removeProperty('--wallpaper-url');
      document.body.classList.remove('has-wallpaper');
    }
    document.documentElement.classList.remove('boot-has-wp');
    document.querySelectorAll('.wp-chip').forEach(function (chip) {
      var active = Number(chip.getAttribute('data-wp')) === idx;
      chip.classList.toggle('active', active);
      chip.setAttribute('aria-pressed', active ? 'true' : 'false');
    });
    if (persist !== false) writeAppearance({ wp: idx });
  }

  function setPanelOpen(open) {
    if ($('wpPanel')) $('wpPanel').classList.toggle('hidden', !open);
    if ($('wpToggleBtn')) $('wpToggleBtn').setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  function setZen(enable) {
    var next = typeof enable === 'boolean' ? enable : !document.body.classList.contains('zen-mode');
    if (next && !document.body.classList.contains('has-wallpaper')) setWallpaper(1, true);
    document.body.classList.toggle('zen-mode', next);
    setPanelOpen(false);
    if (next) showToast('已进入纯享壁纸模式，单击任意处或按 ESC 退出');
  }

  function initWallpaperControls() {
    var panel = $('wpPanel');
    if ($('wpToggleBtn')) $('wpToggleBtn').addEventListener('click', function (e) {
      e.stopPropagation();
      setPanelOpen(panel ? panel.classList.contains('hidden') : false);
    });
    if ($('wpCloseBtn')) $('wpCloseBtn').addEventListener('click', function () { setPanelOpen(false); });
    document.addEventListener('click', function (e) {
      if (!panel || panel.classList.contains('hidden')) return;
      if (!panel.contains(e.target) && (!$('wpToggleBtn') || !$('wpToggleBtn').contains(e.target))) setPanelOpen(false);
    });

    var opSlider = $('opacitySlider');
    if (opSlider) opSlider.addEventListener('input', function (e) {
      var v = Number(e.target.value);
      document.documentElement.style.setProperty('--card-opacity', (v / 100).toFixed(2));
      if ($('opacityValLabel')) $('opacityValLabel').textContent = v + '%';
      writeAppearance({ opacity: v });
    });
    var blurSlider = $('blurSlider');
    if (blurSlider) blurSlider.addEventListener('input', function (e) {
      var v = Number(e.target.value);
      document.documentElement.style.setProperty('--wallpaper-blur', v + 'px');
      if ($('blurValLabel')) $('blurValLabel').textContent = v + ' px';
      writeAppearance({ blur: v });
    });
    document.querySelectorAll('.wp-chip').forEach(function (chip) {
      chip.addEventListener('click', function () {
        var idx = Number(chip.getAttribute('data-wp'));
        setWallpaper(idx, true);
        showToast(idx === 0 ? '已恢复柔和网格渐变背景' : '已切换壁纸预设 #' + idx);
      });
    });

    var prefs = readAppearance();
    setWallpaper(typeof prefs.wp === 'number' ? prefs.wp : 0, false);
    if (typeof prefs.opacity === 'number') {
      var ov = Math.min(96, Math.max(45, prefs.opacity));
      document.documentElement.style.setProperty('--card-opacity', (ov / 100).toFixed(2));
      if (opSlider) opSlider.value = String(ov);
      if ($('opacityValLabel')) $('opacityValLabel').textContent = ov + '%';
    }
    if (typeof prefs.blur === 'number') {
      var bv = Math.min(12, Math.max(0, prefs.blur));
      document.documentElement.style.setProperty('--wallpaper-blur', bv + 'px');
      if (blurSlider) blurSlider.value = String(bv);
      if ($('blurValLabel')) $('blurValLabel').textContent = bv + ' px';
    }

    if ($('zenBtn')) $('zenBtn').addEventListener('click', function (e) { e.stopPropagation(); setZen(true); });
    if ($('zenPanelBtn')) $('zenPanelBtn').addEventListener('click', function (e) { e.stopPropagation(); setZen(true); });
    if ($('zenExitHint')) $('zenExitHint').addEventListener('click', function (e) { e.stopPropagation(); setZen(false); });
    document.addEventListener('click', function () {
      if (document.body.classList.contains('zen-mode')) setZen(false);
    });
  }

  /* ==========================================================================
     3. 导航、滚动侦测与返回顶部
     ========================================================================== */
  function setMobileNav(open) {
    var nav = $('mobileNav');
    var btn = $('mobileNavToggle');
    if (nav) nav.classList.toggle('open', open);
    if (btn) {
      btn.setAttribute('aria-expanded', open ? 'true' : 'false');
      btn.setAttribute('aria-label', open ? '收起菜单' : '展开菜单');
    }
  }

  function initHeaderAndNav() {
    if ($('mobileNavToggle')) $('mobileNavToggle').addEventListener('click', function (e) {
      e.stopPropagation();
      var open = !$('mobileNav') || !$('mobileNav').classList.contains('open');
      setMobileNav(open);
    });
    if ($('mobileNav')) $('mobileNav').querySelectorAll('a').forEach(function (a) {
      a.addEventListener('click', function () { setMobileNav(false); });
    });
    document.addEventListener('click', function (e) {
      var nav = $('mobileNav');
      var btn = $('mobileNavToggle');
      if (nav && nav.classList.contains('open') && !nav.contains(e.target) && !(btn && btn.contains(e.target))) setMobileNav(false);
    });

    var navLinks = Array.prototype.slice.call(document.querySelectorAll('.nav-links a'));
    var sections = navLinks.map(function (a) {
      var target = document.querySelector(a.getAttribute('href'));
      return { a: a, sec: target };
    }).filter(function (x) { return !!x.sec; });

    var ticking = false;
    function onScroll() {
      if (ticking) return;
      ticking = true;
      requestAnimationFrame(function () {
        var y = window.scrollY || document.documentElement.scrollTop;
        var docH = document.documentElement.scrollHeight - window.innerHeight;
        if ($('readingProgress')) $('readingProgress').style.width = (docH > 0 ? Math.min(100, (y / docH) * 100) : 0) + '%';
        if ($('backToTopBtn')) $('backToTopBtn').classList.toggle('visible', y > 480);

        var pos = y + 140;
        var currentId = '';
        sections.forEach(function (item) { if (item.sec.offsetTop <= pos) currentId = '#' + item.sec.id; });
        navLinks.forEach(function (a) { a.classList.toggle('active', a.getAttribute('href') === currentId); });
        ticking = false;
      });
    }
    window.addEventListener('scroll', onScroll, { passive: true });
    onScroll();

    if ($('backToTopBtn')) $('backToTopBtn').addEventListener('click', function () {
      window.scrollTo({ top: 0, behavior: smoothBehavior() });
    });
  }

  /* ==========================================================================
     4. 看板娘台词
     ========================================================================== */
  var MASCOT_LINES = [
    '“薄荷正在守护您的 5G 链路哦，当前 RSRP -68 dBm，信号超棒~”',
    '“8 路 SSB 波束全部在线，当前最强波束来自 SSB 0！”',
    '“12 通道芯片结温最高 54.2℃，都在舒舒服服的安全区~”',
    '“ucode 直调 ubus 对象 mt5700d，不再绕 TCP 回环，响应快多啦！”',
    '“通知条和 Toast 都是悬浮毛玻璃卡片，手机电脑都不会挤压网页啦！”',
    '“新消息别忘了去「服务配置 → 通知与推送」试试四类事件的时段窗哦~”'
  ];

  function initMascot() {
    var idx = 0;
    function poke() {
      idx = (idx + 1) % MASCOT_LINES.length;
      if ($('mascotSpeech')) $('mascotSpeech').textContent = MASCOT_LINES[idx];
    }
    if ($('mascotAvatarBtn')) $('mascotAvatarBtn').addEventListener('click', poke);
    if ($('mascotPokeBtn')) $('mascotPokeBtn').addEventListener('click', poke);
  }

  /* ==========================================================================
     5. 在线交互沙盒（射频 / 速率曲线 / 12 通道结温 / 扫频 / 短信 / AT 终端）
     ========================================================================== */
  var activeDemoTab = 'status';
  var dlSamples = [];
  var ulSamples = [];
  var tickCount = 0;

  (function initSamples() {
    for (var i = 0; i < 48; i++) {
      dlSamples.push(300 + Math.sin(i / 4) * 65 + (Math.sin(i * 2.3) * 28));
      ulSamples.push(52 + Math.cos(i / 5) * 11 + (Math.cos(i * 1.7) * 6));
    }
  })();

  function initSpeedChart() {
    drawSpeedChart();
    window.addEventListener('resize', drawSpeedChart, { passive: true });
    setInterval(function () {
      if (document.hidden) return; // 切到后台自动暂停采样与重绘省电
      tickCount++;
      var dl = Math.max(80, Math.min(640, 330 + Math.sin(tickCount / 3) * 70 + (Math.random() - 0.5) * 75));
      var ul = Math.max(12, Math.min(120, 56 + Math.cos(tickCount / 4) * 14 + (Math.random() - 0.5) * 18));
      dlSamples.push(dl); dlSamples.shift();
      ulSamples.push(ul); ulSamples.shift();
      if ($('demoDlSpeed')) $('demoDlSpeed').textContent = dl.toFixed(1);
      if ($('demoUlSpeed')) $('demoUlSpeed').textContent = ul.toFixed(1);
      if (tickCount % 3 === 0) {
        if ($('miniDlSpeed')) $('miniDlSpeed').innerHTML = (dl * 0.26).toFixed(1) + ' <small>Mbps</small>';
        if ($('miniUlSpeed')) $('miniUlSpeed').innerHTML = (ul * 0.3).toFixed(1) + ' <small>Mbps</small>';
      }
      if (activeDemoTab === 'speed') drawSpeedChart();
    }, 1000);
  }

  function drawSpeedChart() {
    var canvas = $('speedChartCanvas');
    if (!canvas || activeDemoTab !== 'speed') return;
    var rect = canvas.getBoundingClientRect();
    if (!rect.width) return;
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    var w = Math.round(rect.width), h = Math.round(rect.height || 260);
    canvas.width = w * dpr; canvas.height = h * dpr;
    var ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    var isDark = document.documentElement.classList.contains('dark');
    var padL = 40, padR = 12, padT = 14, padB = 24;
    var cw = w - padL - padR, ch = h - padT - padB;
    var maxY = 700;

    ctx.strokeStyle = isDark ? 'rgba(148,163,184,0.14)' : 'rgba(100,116,139,0.16)';
    ctx.lineWidth = 1;
    ctx.fillStyle = isDark ? '#94a3b8' : '#64748b';
    ctx.font = '11px ui-monospace, monospace';
    for (var g = 0; g <= 4; g++) {
      var val = (maxY / 4) * g;
      var y = padT + ch - (val / maxY) * ch;
      ctx.beginPath(); ctx.moveTo(padL, y); ctx.lineTo(w - padR, y); ctx.stroke();
      ctx.fillText(String(Math.round(val)), 2, y + 4);
    }

    function plot(series, color, fillTop) {
      ctx.beginPath();
      for (var i = 0; i < series.length; i++) {
        var x = padL + (i / (series.length - 1)) * cw;
        var py = padT + ch - (Math.min(maxY, series[i]) / maxY) * ch;
        if (i === 0) ctx.moveTo(x, py); else ctx.lineTo(x, py);
      }
      ctx.strokeStyle = color; ctx.lineWidth = 2.2; ctx.lineJoin = 'round'; ctx.stroke();
      if (fillTop) {
        ctx.lineTo(padL + cw, padT + ch);
        ctx.lineTo(padL, padT + ch);
        ctx.closePath();
        var grad = ctx.createLinearGradient(0, padT, 0, padT + ch);
        grad.addColorStop(0, fillTop); grad.addColorStop(1, 'rgba(6,182,212,0)');
        ctx.fillStyle = grad; ctx.fill();
      }
    }
    plot(dlSamples, isDark ? '#22d3ee' : '#0891b2', isDark ? 'rgba(34,211,238,0.25)' : 'rgba(8,145,178,0.18)');
    plot(ulSamples, isDark ? '#a78bfa' : '#7c3aed', null);
  }

  function runAtCommand(raw) {
    var cmd = String(raw || '').trim();
    if (!cmd) return;
    var out = $('terminalOutput');
    if (!out) return;
    cmdHistory.push(cmd);
    cmdHistoryIdx = cmdHistory.length;

    var cmdEl = document.createElement('div');
    cmdEl.className = 'term-cmd';
    cmdEl.textContent = '> ' + cmd;
    out.appendChild(cmdEl);

    var reply;
    var upper = cmd.toUpperCase();
    if (upper === 'HELP' || upper === '?') {
      reply = '演示沙盒可用只读指令（仅本地回放）：\n' +
        'ATI · AT^HCSQ? · AT^MONSC · AT^HFREQINFO? · AT^NRSSBID?\n' +
        'AT+CPIN? · AT+COPS? · AT^CHIPTEMP? · AT+CGPADDR · AT+CSQ\n' +
        'AT^DSFLOWQRY · AT^SETAUTODIAL? · AT+C5GQOSRDP=1';
    } else if (AT_RESPONSES[upper]) {
      reply = AT_RESPONSES[upper];
    } else if (upper.indexOf('AT') === 0) {
      reply = 'ERROR (演示沙盒未预置该指令回执，输入 help 查看可用列表)';
    } else {
      reply = '请输入以 AT 开头的指令（例如 ATI），或输入 help 查看指令列表';
    }

    setTimeout(function () {
      var resEl = document.createElement('div');
      resEl.className = 'term-res';
      resEl.textContent = reply;
      out.appendChild(resEl);
      out.scrollTop = out.scrollHeight;
    }, 150);
    out.scrollTop = out.scrollHeight;
  }

  var cmdHistory = [];
  var cmdHistoryIdx = 0;

  var AT_RESPONSES = {
    'ATI': 'Manufacturer: MediaTek\nModel: MT5700M\nRevision: MT5700M_V200R001C20\n+GCAP: +CGSM,+DS\n\nOK',
    'AT^HCSQ?': '^HCSQ: "NR",68,55,31,20\n\nOK',
    'AT^MONSC': '^MONSC: "NR",460,00,513000,128,0A1B2C3,-68,-10,31\n\nOK',
    'AT^HFREQINFO?': '^HFREQINFO: 0,7,41,513000,2565000,100000,513000,2565000,100000\n\nOK',
    'AT+CPIN?': '+CPIN: READY\n\nOK',
    'AT+COPS?': '+COPS: 0,0,"CHINA MOBILE",11\n\nOK',
    'AT^CHIPTEMP?': '^CHIPTEMP: 54.2,51.8,49.6,50.1,46.8,53.4,52.0,47.5,48.3,49.0,43.6,45.1\n\nOK',
    'AT^NRSSBID?': '^NRSSBID: 0,627264,312,0,-77\n^NRSSBID: 1,627264,312,1,-88\n^NRSSBID: 2,627264,312,2,-91\n^NRSSBID: 3,627264,312,3,-86\n...（共 8 路波束）\n\nOK',
    'AT+CGPADDR': '+CGPADDR: 1,192.0.2.23\n\nOK (演示使用 RFC 文档保留网段)',
    'AT+CSQ': '+CSQ: 31,99\n\nOK',
    'AT^DSFLOWQRY': '^DSFLOWQRY: 2024224768,159412224\n\nOK',
    'AT^SETAUTODIAL?': '^SETAUTODIAL: 1,1,0\n\nOK',
    'AT+C5GQOSRDP=1': '+C5GQOSRDP: 1,9,120000000,50000000,120000000,50000000\n\nOK',
    'AT+CREG?': '+CREG: 0,1\n\nOK',
    'AT+CGREG?': '+CGREG: 0,1\n\nOK'
  };

  function initDemoTabs() {
    var btns = Array.prototype.slice.call(document.querySelectorAll('.demo-tab-btn'));
    var panes = document.querySelectorAll('.demo-tab-pane');
    var tabsBar = document.querySelector('.demo-tabs-bar');

    function activateTab(btn, focusTab) {
      var id = btn.getAttribute('data-tab');
      activeDemoTab = id;
      btns.forEach(function (b) {
        var on = b === btn;
        b.classList.toggle('active', on);
        b.setAttribute('aria-selected', on ? 'true' : 'false');
        b.setAttribute('tabindex', on ? '0' : '-1');
      });
      panes.forEach(function (p) { p.classList.add('hidden'); });
      var target = $('demo-tab-' + id);
      if (target) {
        target.classList.remove('hidden');
        if (id === 'speed') drawSpeedChart();
      }
      if (focusTab) btn.focus();
      if (tabsBar && btn.scrollIntoView) {
        var left = btn.offsetLeft - (tabsBar.clientWidth - btn.offsetWidth) / 2;
        tabsBar.scrollTo({ left: Math.max(0, left), behavior: smoothBehavior() });
      }
    }

    btns.forEach(function (btn, idx) {
      btn.addEventListener('click', function () { activateTab(btn, false); });
      btn.addEventListener('keydown', function (e) {
        var nextIdx = null;
        if (e.key === 'ArrowRight') nextIdx = (idx + 1) % btns.length;
        else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + btns.length) % btns.length;
        else if (e.key === 'Home') nextIdx = 0;
        else if (e.key === 'End') nextIdx = btns.length - 1;
        if (nextIdx !== null) {
          e.preventDefault();
          activateTab(btns[nextIdx], true);
        }
      });
    });

    document.querySelectorAll('.temp-sensor').forEach(function (tile) {
      tile.addEventListener('click', function () {
        document.querySelectorAll('.temp-sensor').forEach(function (t) { t.classList.remove('is-active'); });
        tile.classList.add('is-active');
        showToast(tile.getAttribute('data-label') + ' 当前结温：' + tile.getAttribute('data-temp'));
      });
    });

    document.querySelectorAll('.seg-mini-btn[data-usage-src]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        document.querySelectorAll('.seg-mini-btn[data-usage-src]').forEach(function (b) { b.classList.toggle('active', b === btn); });
        var src = btn.getAttribute('data-usage-src');
        showToast(src === 'netdev' ? '已切到 netdev：读 WAN 网口 sysfs 差分，1s 粒度零 AT 负担' : '已切到 modem：读 AT^DSFLOWQRY 累计字节，2s 粒度复用缓存');
      });
    });

    var scanning = false;
    if ($('simScanBtn')) $('simScanBtn').addEventListener('click', function () {
      if (scanning) return;
      scanning = true;
      var btn = $('simScanBtn');
      var wrap = $('scanProgressWrap');
      var bar = $('scanProgressBar');
      btn.disabled = true; btn.textContent = '扫频中...';
      if (wrap) wrap.classList.remove('hidden');
      if (bar) bar.style.width = '0%';
      var pct = 0;
      var timer = setInterval(function () {
        pct += 9;
        if (bar) bar.style.width = Math.min(100, pct) + '%';
        if (pct >= 100) {
          clearInterval(timer);
          var tbody = $('scanTableBody');
          if (tbody && tbody.querySelectorAll('tr').length < 5) {
            var extra = [
              { band: 'n28', type: 'NR', cls: 'emerald', arfcn: '152600', pci: '419', rsrp: '-102 dBm', sinr: '11 dB' },
              { band: 'B1', type: 'LTE', cls: 'cyan', arfcn: '100', pci: '95', rsrp: '-105 dBm', sinr: '8 dB' }
            ];
            extra.forEach(function (c) {
              var tr = document.createElement('tr');
              tr.innerHTML = '<td><span class="pill-tag ' + c.cls + '">' + c.type + '</span> ' + c.band + '</td><td>' + c.arfcn + '</td><td>' + c.pci + '</td><td>' + c.rsrp + '</td><td>' + c.sinr + '</td><td class="align-right"><button type="button" class="btn btn-ghost btn-xs lock-cell-btn" data-band="' + c.band + '" data-pci="' + c.pci + '" data-arfcn="' + c.arfcn + '">模拟锁定</button></td>';
              tbody.appendChild(tr);
            });
          }
          btn.disabled = false; btn.textContent = '重新扫频演示';
          setTimeout(function () { if (wrap) wrap.classList.add('hidden'); }, 600);
          scanning = false;
          showToast('模拟扫频完成：共发现 5 个周边小区（演示数据）');
        }
      }, 120);
    });

    document.addEventListener('click', function (e) {
      var lockBtn = e.target.closest ? e.target.closest('.lock-cell-btn') : null;
      if (lockBtn) {
        if ($('lockTargetText')) $('lockTargetText').textContent = '频段 ' + lockBtn.getAttribute('data-band') + ' · PCI ' + lockBtn.getAttribute('data-pci') + ' · 频点 ' + lockBtn.getAttribute('data-arfcn') + '（演示值）';
        openModal('lockModal');
      }
      var closeBtn = e.target.closest ? e.target.closest('[data-close-modal]') : null;
      if (closeBtn) closeModal(closeBtn.getAttribute('data-close-modal'));
    });

    if ($('lockConfirmBtn')) $('lockConfirmBtn').addEventListener('click', function () {
      closeModal('lockModal');
      showToast('已模拟确认锁频（沙盒环境未发送任何 AT 指令）');
    });

    if ($('smsNewBtn')) $('smsNewBtn').addEventListener('click', function () { openModal('smsModal'); });
    if ($('smsSendBtn')) $('smsSendBtn').addEventListener('click', function () {
      var to = $('smsToInput') ? $('smsToInput').value.trim() : '';
      var body = $('smsBodyInput') ? $('smsBodyInput').value.trim() : '';
      if (!to || !body) { showToast('请填写收件人与短信内容'); return; }
      var list = $('smsList');
      if (list) {
        var item = document.createElement('div');
        item.className = 'chat-msg out';
        item.innerHTML = '<div class="chat-bubble"><div class="chat-meta">发送至 ' + escapeHtml(to) + ' · 刚刚 · UCS2 PDU 演示</div>' + escapeHtml(body) + '</div>';
        list.appendChild(item);
        item.scrollIntoView({ block: 'nearest', behavior: smoothBehavior() });
      }
      closeModal('smsModal');
      showToast('已模拟以 UCS2 PDU 编码发送至 ' + to);
    });

    var atInput = $('terminalInput');
    if ($('terminalSendBtn') && atInput) {
      $('terminalSendBtn').addEventListener('click', function () { runAtCommand(atInput.value); atInput.value = ''; });
      atInput.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') { e.preventDefault(); runAtCommand(atInput.value); atInput.value = ''; }
        else if (e.key === 'ArrowUp' && cmdHistory.length) {
          e.preventDefault();
          cmdHistoryIdx = Math.max(0, cmdHistoryIdx - 1);
          atInput.value = cmdHistory[cmdHistoryIdx] || '';
        } else if (e.key === 'ArrowDown' && cmdHistory.length) {
          e.preventDefault();
          cmdHistoryIdx = Math.min(cmdHistory.length, cmdHistoryIdx + 1);
          atInput.value = cmdHistory[cmdHistoryIdx] || '';
        }
      });
    }
    if ($('terminalClearBtn')) $('terminalClearBtn').addEventListener('click', function () {
      if ($('terminalOutput')) $('terminalOutput').innerHTML = '<div class="term-ok">[SYSTEM] 输出已清空，输入 help 查看可用演示指令。</div>';
    });
    document.querySelectorAll('.quick-at-btn').forEach(function (btn) {
      btn.addEventListener('click', function () { runAtCommand(btn.getAttribute('data-cmd')); });
    });
  }

  /* ==========================================================================
     6. 图赏与全屏预览 Lightbox（仅使用已脱敏审计图片与重绘海报）
     ========================================================================== */
  var GALLERY_ITEMS = [
    { src: 'images/network-status.png', cat: 'desktop', title: '网络状态控制台（v2.4.9 实机大图）', desc: '信号评分、SSB 波束矩阵、驻网链路与流量统计首屏，IP 已脱敏' },
    { src: 'images/status-layout-desktop.png', cat: 'desktop', title: '状态页桌面端浅色布局（实机）', desc: '宽屏三卡并列排布 + 原生线性图标页签栏，桌面宽屏留白清晰' },
    { src: 'images/status-layout-dark.png', cat: 'desktop', title: '状态页桌面端深色模式（实机）', desc: '原生深色卡片与玻璃背景对比度适配，夜间使用更护眼' },
    { src: 'images/status-layout-mobile.png', cat: 'mobile', title: '状态页移动端自适应布局（实机）', desc: '窄屏单列卡片流、药丸式页签切换器与底部主题导航，零横向溢出' },
    { src: 'topology.png', cat: 'arch', poster: true, title: '系统拓扑与数据链路全景架构海报', desc: '3200px 超清重绘：LuCI → rpcd ucode mt5700 → ubus mt5700d → AT 与 IP 数据面' },
    { src: 'auto-dial-sequence.png', cat: 'arch', poster: true, title: '自动拨号与全链路协同时序海报', desc: '3200px 重绘：SETAUTODIAL 回读、双判决、uplink.rs 编排与 DHCP/NAT' }
  ];
  var currentGalleryList = GALLERY_ITEMS.slice();
  var currentLightboxIndex = 0;

  function renderGallery(filter) {
    var grid = $('galleryGrid');
    if (!grid) return;
    currentGalleryList = GALLERY_ITEMS.filter(function (item) {
      return filter === 'all' || item.cat === filter;
    });
    grid.innerHTML = '';
    currentGalleryList.forEach(function (item, idx) {
      var card = document.createElement('article');
      card.className = 'glass-card gallery-item';
      card.setAttribute('tabindex', '0');
      card.setAttribute('role', 'button');
      card.setAttribute('aria-label', '预览大图：' + item.title);
      card.innerHTML =
        '<div class="gallery-thumb' + (item.poster ? ' poster' : '') + '"><img src="' + item.src + '" alt="' + escapeHtml(item.title) + '" loading="lazy"></div>' +
        '<div class="gallery-caption"><div><h4>' + escapeHtml(item.title) + '</h4><p>' + escapeHtml(item.desc) + '</p></div><span class="gallery-zoom">放大 →</span></div>';
      card.addEventListener('click', function () { openLightboxList(currentGalleryList, idx); });
      card.addEventListener('keydown', function (e) {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openLightboxList(currentGalleryList, idx); }
      });
      grid.appendChild(card);
    });
  }

  function openLightboxList(list, idx) {
    if (!list || !list.length) return;
    currentGalleryList = list.slice();
    currentLightboxIndex = (idx + currentGalleryList.length) % currentGalleryList.length;
    var item = currentGalleryList[currentLightboxIndex];
    if ($('lightboxImg')) { $('lightboxImg').src = item.src; $('lightboxImg').alt = item.title; }
    if ($('lightboxCaption')) $('lightboxCaption').textContent = item.title + ' — ' + item.desc;
    if ($('lightboxCounter')) $('lightboxCounter').textContent = (currentLightboxIndex + 1) + ' / ' + currentGalleryList.length;
    var lb = $('lightboxModal');
    if (lb && lb.classList.contains('hidden')) openModal('lightboxModal');
  }

  function closeLightbox() {
    if ($('lightboxModal') && !$('lightboxModal').classList.contains('hidden')) closeModal('lightboxModal');
  }

  function initGallery() {
    renderGallery('all');
    document.querySelectorAll('.filter-pill').forEach(function (pill) {
      pill.addEventListener('click', function () {
        document.querySelectorAll('.filter-pill').forEach(function (p) {
          var on = p === pill;
          p.classList.toggle('active', on);
          p.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        renderGallery(pill.getAttribute('data-filter'));
      });
    });

    if ($('openArchPosterBtn')) $('openArchPosterBtn').addEventListener('click', function () {
      var posters = GALLERY_ITEMS.filter(function (i) { return i.cat === 'arch'; });
      openLightboxList(posters, 0);
    });
    if ($('openSeqPosterBtn')) $('openSeqPosterBtn').addEventListener('click', function () {
      var posters = GALLERY_ITEMS.filter(function (i) { return i.cat === 'arch'; });
      openLightboxList(posters, 1);
    });

    if ($('lbPrevBtn')) $('lbPrevBtn').addEventListener('click', function (e) { e.stopPropagation(); openLightboxList(currentGalleryList, currentLightboxIndex - 1); });
    if ($('lbNextBtn')) $('lbNextBtn').addEventListener('click', function (e) { e.stopPropagation(); openLightboxList(currentGalleryList, currentLightboxIndex + 1); });
    if ($('lbCloseBtn')) $('lbCloseBtn').addEventListener('click', closeLightbox);
    if ($('lightboxModal')) $('lightboxModal').addEventListener('click', function (e) {
      if (e.target === $('lightboxModal')) closeLightbox();
    });

    var touchX = null;
    if ($('lightboxModal')) {
      $('lightboxModal').addEventListener('touchstart', function (e) {
        if (e.touches && e.touches.length) touchX = e.touches[0].clientX;
      }, { passive: true });
      $('lightboxModal').addEventListener('touchend', function (e) {
        if (touchX == null || !e.changedTouches || !e.changedTouches.length) return;
        var dx = e.changedTouches[0].clientX - touchX;
        if (Math.abs(dx) > 50) openLightboxList(currentGalleryList, currentLightboxIndex + (dx < 0 ? 1 : -1));
        touchX = null;
      }, { passive: true });
    }
  }

  /* ==========================================================================
     7. 模态框、键盘快捷键与安装标签页
     ========================================================================== */
  function syncModalLock() {
    var anyOpen = Array.prototype.some.call(document.querySelectorAll('.modal-backdrop'), function (el) {
      return !el.classList.contains('hidden');
    });
    document.body.classList.toggle('modal-open', anyOpen);
    if (!anyOpen && lastFocused && document.contains(lastFocused)) {
      try { lastFocused.focus({ preventScroll: true }); } catch (e) { /* ignore */ }
    }
  }

  function openModal(id) {
    var el = $(id);
    if (!el) return;
    lastFocused = document.activeElement;
    el.classList.remove('hidden');
    syncModalLock();
    var focusable = el.querySelector('input, textarea, button');
    if (focusable) setTimeout(function () { try { focusable.focus({ preventScroll: true }); } catch (e) {} }, 30);
  }

  function closeModal(id) {
    var el = $(id);
    if (!el) return;
    el.classList.add('hidden');
    syncModalLock();
  }

  function initInstallAndGlobal() {
    document.querySelectorAll('.seg-btn[data-install]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        var tab = btn.getAttribute('data-install');
        document.querySelectorAll('.seg-btn[data-install]').forEach(function (b) {
          var on = b === btn;
          b.classList.toggle('active', on);
          b.setAttribute('aria-selected', on ? 'true' : 'false');
        });
        document.querySelectorAll('.install-pane').forEach(function (p) { p.classList.add('hidden'); });
        var target = $('install-' + tab);
        if (target) target.classList.remove('hidden');
      });
    });

    document.addEventListener('click', function (e) {
      var copyBtn = e.target.closest ? e.target.closest('[data-clipboard]') : null;
      if (copyBtn) {
        var text = copyBtn.getAttribute('data-clipboard');
        copyText(text).then(function (ok) { showToast(ok ? '命令已复制到剪贴板' : '复制失败，请手动选中复制'); });
        var orig = copyBtn.textContent;
        copyBtn.textContent = '已复制 ✓';
        setTimeout(function () { copyBtn.textContent = orig; }, 1500);
      }
    });

    ['lockModal', 'smsModal'].forEach(function (id) {
      var el = $(id);
      if (el) el.addEventListener('click', function (e) { if (e.target === el) closeModal(id); });
    });

    if ($('copyMainInstallBtn')) $('copyMainInstallBtn').addEventListener('click', function () {
      var tpl = '# OpenWrt 25.12（apk，将 <ARCH> 替换为 /etc/apk/arch 首行值）\n' +
        'apk add --allow-untrusted ./<ARCH>-luci-app-mt5700-*.apk ./<ARCH>-luci-i18n-mt5700-zh-cn-*.apk\n\n' +
        '# OpenWrt 24.10（opkg）\n' +
        'opkg install ./<ARCH>-luci-app-mt5700_*_<ARCH>.ipk ./<ARCH>-luci-i18n-mt5700-zh-cn_*.ipk';
      copyText(tpl).then(function () { showToast('安装模板已复制'); });
    });

    window.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') {
        if (document.body.classList.contains('zen-mode')) setZen(false);
        setPanelOpen(false);
        closeLightbox();
        closeModal('lockModal');
        closeModal('smsModal');
        setMobileNav(false);
        return;
      }
      var lb = $('lightboxModal');
      if (lb && !lb.classList.contains('hidden')) {
        if (e.key === 'ArrowLeft') { e.preventDefault(); openLightboxList(currentGalleryList, currentLightboxIndex - 1); }
        else if (e.key === 'ArrowRight') { e.preventDefault(); openLightboxList(currentGalleryList, currentLightboxIndex + 1); }
      }
    });
  }

  /* ==========================================================================
     8. GitHub Stars 与动态 Release 下载中心（离线兜底 + 在线精确同步）
     ========================================================================== */
  function buildAssetMap(list) {
    var map = {};
    (list || []).forEach(function (entry) {
      if (Array.isArray(entry)) {
        map[entry[0]] = { name: entry[0], size: entry[1], browser_download_url: 'https://github.com/LianXia233/luci-app-mt5700/releases/download/' + FALLBACK_TAG + '/' + entry[0] };
      } else if (entry && entry.name) {
        map[entry.name] = entry;
      }
    });
    return map;
  }

  var releaseModel = {
    tag: FALLBACK_TAG,
    htmlUrl: REPO_WEB + '/releases/tag/' + FALLBACK_TAG,
    pubDate: '',
    fromApi: false,
    assets: buildAssetMap(FALLBACK_NAMES)
  };

  var dlState = { fe: 'mt5700', arch: 'aarch64_cortex-a53', fmt: 'apk' };

  function channelUrl(raw) {
    if (!raw) return '';
    return currentChannel === 'acg2' ? ACG2_PREFIX + raw : raw;
  }

  function findMainAsset(arch, fe, fmt) {
    var prefix = arch + '-luci-app-' + fe;
    var suffix = fmt === 'apk' ? '.apk' : '.ipk';
    var names = Object.keys(releaseModel.assets);
    for (var i = 0; i < names.length; i++) {
      var n = names[i];
      if (n.indexOf(prefix) === 0 && n.slice(-suffix.length) === suffix) return releaseModel.assets[n];
    }
    return null;
  }

  function findLangAsset(arch, fe, fmt) {
    var prefix = arch + '-luci-i18n-' + fe + '-zh-cn';
    var sep = fmt === 'apk' ? '-' : '_';
    var suffix = '.' + fmt;
    var names = Object.keys(releaseModel.assets);
    for (var i = 0; i < names.length; i++) {
      var n = names[i];
      if (n.indexOf(prefix + sep) === 0 && n.slice(-suffix.length) === suffix) return releaseModel.assets[n];
    }
    return null;
  }

  function findExactAsset(name) {
    return releaseModel.assets[name] || null;
  }

  function renderDownloads() {
    var feInfo = FE_LABELS[dlState.fe];
    var arch = dlState.arch;
    var fmt = dlState.fmt;
    var main = findMainAsset(arch, dlState.fe, fmt);
    var lang = findLangAsset(arch, dlState.fe, fmt);

    if ($('dlBundleTitle')) $('dlBundleTitle').textContent = feInfo.name + ' · ' + arch + ' · ' + fmt.toUpperCase();
    if ($('dlBundleHint')) $('dlBundleHint').textContent = '安装菜单入口：' + feInfo.menu + ' · 主包与语言包需在同一条命令里一起安装';

    var listEl = $('dlFileList');
    var rows = [];
    var urls = [];
    if (main) {
      rows.push({
        role: '主程序包', roleCls: '', asset: main,
        desc: feInfo.name + ' 前端 + 内嵌 Rust/Tokio 后端 ' + feInfo.pkg,
        btnText: '下载主包 (.' + fmt + ')', primary: true
      });
      urls.push(main.browser_download_url);
    }
    if (lang) {
      rows.push({
        role: '中文语言包', roleCls: 'lang', asset: lang,
        desc: '版本号由 LuCI 独立生成（体积小属正常），安装时必须与主包一起指定',
        btnText: '下载语言包', primary: false
      });
      urls.push(lang.browser_download_url);
    }

    if (listEl) {
      listEl.innerHTML = rows.map(function (r) {
        var href = channelUrl(r.asset.browser_download_url);
        var sizeTxt = formatBytes(r.asset.size);
        return '<div class="dl-file-row">' +
          '<div class="dl-file-info">' +
          '<span class="dl-file-role ' + r.roleCls + '">' + r.role + '</span>' +
          '<div class="dl-file-name">' + escapeHtml(r.asset.name) + '</div>' +
          '<div class="dl-file-meta">' + escapeHtml(r.desc) + (sizeTxt ? ' · ' + sizeTxt : '') + '</div>' +
          '</div>' +
          '<a class="btn ' + (r.primary ? 'btn-primary' : 'btn-secondary') + ' btn-sm" href="' + escapeHtml(href) + '" target="_blank" rel="noopener noreferrer">' + r.btnText + '</a>' +
          '</div>';
      }).join('');
    }

    var sha = findExactAsset('SHA256SUMS');
    var shaLine = sha ? 'wget -O SHA256SUMS \'' + channelUrl(sha.browser_download_url) + '\'\n' : '';
    var script = 'cd /tmp\n';
    rows.forEach(function (r) {
      script += 'wget -O \'' + r.asset.name + '\' \'' + channelUrl(r.asset.browser_download_url) + '\'\n';
    });
    script += shaLine;
    script += (fmt === 'apk'
      ? 'apk add --allow-untrusted ' + rows.map(function (r) { return "'./" + r.asset.name + "'"; }).join(' ')
      : 'opkg install ' + rows.map(function (r) { return "'./" + r.asset.name + "'"; }).join(' '));
    if ($('dlScriptPreview')) $('dlScriptPreview').textContent = script;

    // 全架构速查表（标准前端）
    if ($('archQuickTableBody')) {
      var html = '';
      ARCHES.forEach(function (a) {
        var aMain = findMainAsset(a, 'mt5700', 'apk');
        var iMain = findMainAsset(a, 'mt5700', 'ipk');
        html += '<tr><td><code>' + a + '</code></td><td>' + escapeHtml(ARCH_LABELS[a]) + '</td>' +
          '<td>' + (aMain ? '<a class="dl-quick-link" href="' + escapeHtml(channelUrl(aMain.browser_download_url)) + '" target="_blank" rel="noopener noreferrer">下载 .apk ↓</a>' : '—') + '</td>' +
          '<td>' + (iMain ? '<a class="dl-quick-link" href="' + escapeHtml(channelUrl(iMain.browser_download_url)) + '" target="_blank" rel="noopener noreferrer">下载 .ipk ↓</a>' : '—') + '</td></tr>';
      });
      $('archQuickTableBody').innerHTML = html;
    }

    // 底部附加链接：SHA256SUMS / ARCH-GUIDE / 当前版本 Release 页
    if ($('releaseMetaLinks')) {
      var links = [];
      ['SHA256SUMS', 'ARCH-GUIDE.txt'].forEach(function (n) {
        var a = findExactAsset(n);
        if (a) links.push('<a class="rel-meta-link" href="' + escapeHtml(channelUrl(a.browser_download_url)) + '" target="_blank" rel="noopener noreferrer" download>' + n + '</a>');
      });
      links.push('<a class="rel-meta-link" href="' + escapeHtml(releaseModel.htmlUrl) + '" target="_blank" rel="noopener noreferrer">查看 ' + escapeHtml(releaseModel.tag) + ' Release 详情 ↗</a>');
      $('releaseMetaLinks').innerHTML = links.join('');
    }
  }

  function applyReleaseMeta(meta) {
    if ($('latestReleaseTag')) $('latestReleaseTag').textContent = meta.tag;
    if ($('navVersionBadge')) $('navVersionBadge').textContent = meta.tag;
    if ($('releaseNotesLink')) $('releaseNotesLink').setAttribute('href', meta.htmlUrl);
    if ($('releasePubDate')) {
      $('releasePubDate').textContent = meta.pubDate ? '（发布于 ' + meta.pubDate.slice(0, 10) + '）' : '';
    }
  }

  function applyReleaseData(data, fromCache) {
    if (!data || !data.tag_name || !/^v\d+\.\d+\.\d+$/.test(data.tag_name) || !Array.isArray(data.assets) || !data.assets.length) return false;
    releaseModel = {
      tag: data.tag_name,
      htmlUrl: data.html_url || (REPO_WEB + '/releases/tag/' + data.tag_name),
      pubDate: data.published_at || '',
      fromApi: true,
      assets: buildAssetMap(data.assets)
    };
    applyReleaseMeta(releaseModel);
    renderDownloads();
    if ($('releaseAssetsStatus')) {
      $('releaseAssetsStatus').textContent = (fromCache ? '已载入缓存的 ' : '已同步最新正式版 ') + data.tag_name + ' 完整安装包与对应语言包清单';
    }
    return true;
  }

  function initReleases() {
    // 先渲染静态精确兜底（v2.4.9 全量真实链接），确保 API 超时/限额也立即可下载
    applyReleaseMeta(releaseModel);
    renderDownloads();

    document.querySelectorAll('.choice-pill[data-fe]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        dlState.fe = btn.getAttribute('data-fe');
        document.querySelectorAll('.choice-pill[data-fe]').forEach(function (b) {
          var on = b === btn; b.classList.toggle('active', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        renderDownloads();
      });
    });
    document.querySelectorAll('.choice-pill[data-arch]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        dlState.arch = btn.getAttribute('data-arch');
        document.querySelectorAll('.choice-pill[data-arch]').forEach(function (b) {
          var on = b === btn; b.classList.toggle('active', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        renderDownloads();
      });
    });
    document.querySelectorAll('.choice-pill[data-fmt]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        dlState.fmt = btn.getAttribute('data-fmt');
        document.querySelectorAll('.choice-pill[data-fmt]').forEach(function (b) {
          var on = b === btn; b.classList.toggle('active', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        renderDownloads();
      });
    });

    document.querySelectorAll('.dl-ch-btn').forEach(function (btn) {
      btn.addEventListener('click', function () {
        currentChannel = btn.getAttribute('data-dl-channel') === 'acg2' ? 'acg2' : 'direct';
        document.querySelectorAll('.dl-ch-btn').forEach(function (b) {
          var on = b === btn; b.classList.toggle('active', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        renderDownloads();
        showToast(currentChannel === 'acg2' ? '已启用下载加速链接（所有下载按钮同步生效）' : '已恢复 GitHub 官方直连链接');
      });
    });

    if ($('copyDlScriptBtn')) $('copyDlScriptBtn').addEventListener('click', function () {
      copyText($('dlScriptPreview') ? $('dlScriptPreview').textContent : '').then(function (ok) {
        showToast(ok ? '下载安装脚本已复制（粘贴到路由器 SSH 执行）' : '复制失败，请手动复制');
      });
    });

    try {
      var raw = sessionStorage.getItem(REL_CACHE_KEY);
      if (raw) {
        var cached = JSON.parse(raw);
        if (cached && cached.ts && Date.now() - cached.ts < REL_CACHE_TTL && applyReleaseData(cached.data, true)) return;
      }
    } catch (e) {}

    var ctrl = typeof AbortController !== 'undefined' ? new AbortController() : null;
    var timer = ctrl ? setTimeout(function () { ctrl.abort(); }, 8000) : null;
    fetch(REPO_API + '/releases/latest', {
      headers: { Accept: 'application/vnd.github+json' },
      signal: ctrl ? ctrl.signal : undefined
    })
      .then(function (r) { if (!r.ok) throw new Error('HTTP ' + r.status); return r.json(); })
      .then(function (data) {
        if (timer) clearTimeout(timer);
        if (applyReleaseData(data, false)) {
          try { sessionStorage.setItem(REL_CACHE_KEY, JSON.stringify({ ts: Date.now(), data: { tag_name: data.tag_name, html_url: data.html_url, published_at: data.published_at, assets: data.assets } })); } catch (e) {}
        }
      })
      .catch(function () {
        if (timer) clearTimeout(timer);
        if ($('releaseAssetsStatus')) $('releaseAssetsStatus').textContent = '云端自动同步受限（GitHub API 限额或网络原因），上方 ' + releaseModel.tag + ' 官方直达链接已预置可直接下载';
      });

    fetch(REPO_API)
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (data) {
        if (data && typeof data.stargazers_count === 'number' && $('githubStarCount')) {
          $('githubStarCount').textContent = data.stargazers_count >= 1000 ? (data.stargazers_count / 1000).toFixed(1) + 'k' : String(data.stargazers_count);
        }
      })
      .catch(function () {});
  }

  /* ==========================================================================
     启动入口
     ========================================================================== */
  document.addEventListener('DOMContentLoaded', function () {
    initTheme();
    initWallpaperControls();
    initHeaderAndNav();
    initMascot();
    initDemoTabs();
    initSpeedChart();
    initGallery();
    initInstallAndGlobal();
    initReleases();
  });
})();
