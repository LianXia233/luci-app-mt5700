'use strict';

(function () {
  // Original two remote wallpapers preserved verbatim. Index 0 is the CSS gradient grid mode.
  var WALLPAPERS = [
    '',
    'https://files.seeusercontent.com/2026/10/31/aE1a/145952531_p1.jpg',
    'https://files.seeusercontent.com/2026/06/29/uu4H/bg1.jpg'
  ];
  var THEME_KEY = 'mt5700_pages_theme';
  var APPEARANCE_KEY = 'mt5700_pages_appearance_v1';
  var REL_CACHE_KEY = 'mt5700_rel_assets_cache_v1';
  var REL_CACHE_TTL = 15 * 60 * 1000;
  var REPO_API = 'https://api.github.com/repos/LianXia233/luci-app-mt5700';
  var ACG2_PREFIX = 'https://gh.acg2.mom/';
  var currentWp = 0;
  var currentChannel = 'direct';

  var GALLERY_ITEMS = [
    { src: 'images/network-status.png', cat: 'desktop', title: '网络状态总控制台', desc: 'RSRP / SINR 射频看板、CA 聚合、双轨速率与 7 通道结温' },
    { src: 'images/schedule-layout-desktop.png', cat: 'desktop', title: '定时锁频策略编排（桌面端）', desc: '多时段 4G/5G 频段与 PCI 自动切换，避免夜间基站休眠掉线' },
    { src: 'images/schedule-layout-dark.png', cat: 'mobile-dark', title: '夜间模式自适应界面', desc: '自动识别 Aurora / Argon / Vantage / Bootstrap 主题明暗' },
    { src: 'images/schedule-layout-mobile.png', cat: 'mobile-dark', title: '移动端响应式布局', desc: '小屏自适应卡片与底部配置抽屉（Bottom Sheet）交互' },
    { src: 'images/notice-float.png', cat: 'desktop', title: '全局悬浮提示条与弹窗对比度', desc: 'fixed 悬浮通知不挤压页面布局，明暗主题文字清晰可读' },
    { src: 'auto-dial-sequence.png', cat: 'arch', title: '自动拨号与全链路对账时序', desc: '串口独占调度、CDC_NCM 接口状态机与断流自愈重拨' },
    { src: 'topology.png', cat: 'arch', title: '系统全栈拓扑架构图', desc: 'LuCI 12 视图 ↔ rpcd/ucode ↔ Rust/Tokio ↔ MT5700M 模组' }
  ];

  var MASCOT_LINES = [
    '“薄荷正在守护您的 5G 链路哦，当前 RSRP -85 dBm，网络超顺畅~”',
    '“检测到 5G n78 100MHz 载波已就绪，下行 256QAM 已激活！”',
    '“7 通道芯片综合均温 51.9℃，全部处于健康安全区~”',
    '“v2.4.6 修复定版：模组设置页 IMEI 复制在 HTTP 非安全上下文亦可正常写入剪贴板！”',
    '“AT 调试终端已升级为 9 条高频只读 + 46 条分组手册指令库啦~”',
    '“支持 QQ 机器人扫码一键绑定，断网/短信告警直达手机！”'
  ];

  var AT_RESPONSES = {
    'AT^HCSQ?': '^HCSQ: "NR",55,52,24,18\n\nOK',
    'ATI': 'Manufacturer: MediaTek\nModel: MT5700M\nRevision: MT5700M_V200R001C20\n+GCAP: +CGSM,+DS\n\nOK',
    'AT+CPIN?': '+CPIN: READY\n\nOK',
    'AT^ICCID?': '^ICCID: 898600XXXXXXXXXXXXXX\n\nOK',
    'AT+CIMI': '46000XXXXXXXXXX\n\nOK',
    'AT+CREG?': '+CREG: 0,1\n\nOK',
    'AT+CGREG?': '+CGREG: 0,1\n\nOK',
    'AT^NWTIME?': '^NWTIME: "26/11/27,22:18:05+32,00"\n\nOK',
    'AT+CGSN': '860000000000000 (示例占位)\n\nOK',
    'AT^MONSC': '^MONSC: "NR",460,00,627264,312,0A1B2C3,-85,-11,24\n\nOK',
    'AT^HFREQINFO?': '^HFREQINFO: 0,7,78,627264,3500000,100000,627264,3500000,100000\n\nOK',
    'AT+CSQ': '+CSQ: 31,99\n\nOK',
    'AT': 'OK'
  };

  function $(id) { return document.getElementById(id); }

  function escapeHtml(str) {
    return String(str == null ? '' : str).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function smoothBehavior() {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth';
  }

  function showToast(msg) {
    var stack = $('toastStack');
    if (!stack) return;
    while (stack.children.length >= 3 && stack.firstChild) {
      stack.removeChild(stack.firstChild);
    }
    var el = document.createElement('div');
    el.className = 'toast-item';
    el.textContent = msg;
    stack.appendChild(el);
    setTimeout(function () {
      if (el.parentNode) el.parentNode.removeChild(el);
    }, 2400);
  }

  function copyText(text, label) {
    if (!text) {
      showToast('没有可复制的内容');
      return Promise.resolve(false);
    }
    function fallback() {
      var ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      var ok = false;
      try { ok = document.execCommand('copy'); } catch (e) { ok = false; }
      document.body.removeChild(ta);
      if (ok) showToast(label || '已复制到剪贴板');
      else showToast('复制失败，请手动选中复制');
      return ok;
    }
    if (navigator.clipboard && window.isSecureContext) {
      return navigator.clipboard.writeText(text).then(function () {
        showToast(label || '已复制到剪贴板');
        return true;
      }).catch(function () { return fallback(); });
    }
    return Promise.resolve(fallback());
  }

  /* 1. Theme (Light / Dark) */
  function applyTheme(dark, silent) {
    var html = document.documentElement;
    if (dark) html.classList.add('dark');
    else html.classList.remove('dark');

    var lbl = $('themeToggleText');
    if (lbl) lbl.textContent = dark ? '浅色' : '夜间';
    var btn = $('themeToggleBtn');
    if (btn) btn.setAttribute('aria-label', dark ? '当前为夜间模式，点击切换日间模式' : '当前为日间模式，点击切换夜间模式');
    var demoLbl = $('consoleThemeBtn');
    if (demoLbl) demoLbl.textContent = dark ? '切回日间预览' : '夜间模式预览';

    try { localStorage.setItem(THEME_KEY, dark ? 'dark' : 'light'); } catch (e) {}
    if (!silent) showToast(dark ? '已切换至夜间模式' : '已切换至日间模式');
    if (speedChartRedraw) speedChartRedraw();
  }

  function initTheme() {
    var saved = null;
    try { saved = localStorage.getItem(THEME_KEY); } catch (e) {}
    var preferDark = saved === 'dark' || (!saved && window.matchMedia('(prefers-color-scheme: dark)').matches && false);
    applyTheme(preferDark, true);

    var btn = $('themeToggleBtn');
    if (btn) btn.addEventListener('click', function () {
      applyTheme(!document.documentElement.classList.contains('dark'));
    });
    var cbtn = $('consoleThemeBtn');
    if (cbtn) cbtn.addEventListener('click', function () {
      applyTheme(!document.documentElement.classList.contains('dark'));
    });
  }

  /* 2. Wallpaper & Glass Controls + Zen Mode */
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

  function setZen(enable) {
    var next = typeof enable === 'boolean' ? enable : !document.body.classList.contains('zen-mode');
    if (next && !document.body.classList.contains('has-wallpaper')) {
      setWallpaper(1, true);
    }
    document.body.classList.toggle('zen-mode', next);
    var panel = $('wpPanel');
    var toggle = $('wpToggleBtn');
    if (panel) panel.classList.add('hidden');
    if (toggle) toggle.setAttribute('aria-expanded', 'false');
    if (next) showToast('已进入纯享壁纸模式，单击任意处或按 ESC 退出');
  }

  function setPanelOpen(open) {
    var panel = $('wpPanel');
    var toggle = $('wpToggleBtn');
    if (!panel || !toggle) return;
    panel.classList.toggle('hidden', !open);
    toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  function initWallpaperControls() {
    var toggle = $('wpToggleBtn');
    var panel = $('wpPanel');
    var closeBtn = $('wpCloseBtn');

    if (toggle) toggle.addEventListener('click', function (e) {
      e.stopPropagation();
      if (panel) setPanelOpen(panel.classList.contains('hidden'));
    });
    if (closeBtn) closeBtn.addEventListener('click', function () { setPanelOpen(false); });
    document.addEventListener('click', function (e) {
      if (!panel || panel.classList.contains('hidden')) return;
      if (!panel.contains(e.target) && (!toggle || !toggle.contains(e.target))) {
        setPanelOpen(false);
      }
    });

    var opSlider = $('opacitySlider');
    var opLabel = $('opacityValLabel');
    if (opSlider) opSlider.addEventListener('input', function (e) {
      var v = Number(e.target.value);
      document.documentElement.style.setProperty('--card-opacity', (v / 100).toFixed(2));
      if (opLabel) opLabel.textContent = v + '%';
      writeAppearance({ opacity: v });
    });

    var blurSlider = $('blurSlider');
    var blurLabel = $('blurValLabel');
    if (blurSlider) blurSlider.addEventListener('input', function (e) {
      var v = Number(e.target.value);
      document.documentElement.style.setProperty('--wallpaper-blur', v + 'px');
      if (blurLabel) blurLabel.textContent = v + ' px';
      writeAppearance({ blur: v });
    });

    document.querySelectorAll('.wp-chip').forEach(function (chip) {
      chip.addEventListener('click', function () {
        var idx = Number(chip.getAttribute('data-wp'));
        setWallpaper(idx, true);
        showToast(idx === 0 ? '已恢复柔和网格渐变背景' : '已切换壁纸预设 #' + idx);
      });
    });

    // Restore saved appearance preferences.
    var prefs = readAppearance();
    setWallpaper(typeof prefs.wp === 'number' ? prefs.wp : 0, false);
    if (typeof prefs.opacity === 'number') {
      var ov = Math.min(96, Math.max(45, prefs.opacity));
      document.documentElement.style.setProperty('--card-opacity', (ov / 100).toFixed(2));
      if (opSlider) opSlider.value = String(ov);
      if (opLabel) opLabel.textContent = ov + '%';
    }
    if (typeof prefs.blur === 'number') {
      var bv = Math.min(12, Math.max(0, prefs.blur));
      document.documentElement.style.setProperty('--wallpaper-blur', bv + 'px');
      if (blurSlider) blurSlider.value = String(bv);
      if (blurLabel) blurLabel.textContent = bv + ' px';
    }

    var zenBtn = $('zenBtn');
    var zenPanelBtn = $('zenPanelBtn');
    var zenExit = $('zenExitHint');
    if (zenBtn) zenBtn.addEventListener('click', function (e) { e.stopPropagation(); setZen(true); });
    if (zenPanelBtn) zenPanelBtn.addEventListener('click', function (e) { e.stopPropagation(); setZen(true); });
    if (zenExit) zenExit.addEventListener('click', function (e) { e.stopPropagation(); setZen(false); });
    document.addEventListener('click', function () {
      if (document.body.classList.contains('zen-mode')) setZen(false);
    });
  }

  /* 3. Mobile Nav, Scroll Spy & Back To Top */
  function initHeaderAndNav() {
    var btn = $('mobileNavToggle');
    var nav = $('mobileNav');
    function setMenuOpen(open) {
      if (!nav || !btn) return;
      nav.classList.toggle('open', open);
      btn.setAttribute('aria-expanded', open ? 'true' : 'false');
      btn.setAttribute('aria-label', open ? '收起菜单' : '展开菜单');
    }
    if (btn && nav) {
      btn.addEventListener('click', function (e) {
        e.stopPropagation();
        setMenuOpen(!nav.classList.contains('open'));
      });
      nav.querySelectorAll('a').forEach(function (a) {
        a.addEventListener('click', function () { setMenuOpen(false); });
      });
      document.addEventListener('click', function (e) {
        if (nav.classList.contains('open') && !nav.contains(e.target) && !btn.contains(e.target)) {
          setMenuOpen(false);
        }
      });
    }

    var progress = $('readingProgress');
    var backTop = $('backToTopBtn');
    var sectionLinks = Array.prototype.slice.call(document.querySelectorAll('.nav-links a[href^="#"]'));
    var sections = sectionLinks.map(function (a) {
      return document.querySelector(a.getAttribute('href'));
    }).filter(Boolean);

    function onScroll() {
      var doc = document.documentElement;
      var max = Math.max(1, doc.scrollHeight - window.innerHeight);
      var pct = Math.min(100, Math.max(0, (window.scrollY / max) * 100));
      if (progress) progress.style.width = pct + '%';
      if (backTop) backTop.classList.toggle('visible', window.scrollY > 480);

      var currentId = '';
      sections.forEach(function (sec) {
        if (sec.getBoundingClientRect().top <= 130) currentId = sec.id;
      });
      sectionLinks.forEach(function (a) {
        if (a.getAttribute('href') === '#' + currentId) a.setAttribute('aria-current', 'true');
        else a.removeAttribute('aria-current');
      });
    }
    window.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    if (backTop) backTop.addEventListener('click', function () {
      window.scrollTo({ top: 0, behavior: smoothBehavior() });
    });
  }

  /* 4. Mascot Poke */
  function initMascot() {
    var idx = 0;
    function poke() {
      idx = (idx + 1) % MASCOT_LINES.length;
      var speech = $('mascotSpeech');
      if (speech) speech.textContent = MASCOT_LINES[idx];
    }
    var avatar = $('mascotAvatarBtn');
    var pokeBtn = $('mascotPokeBtn');
    if (avatar) avatar.addEventListener('click', poke);
    if (pokeBtn) pokeBtn.addEventListener('click', poke);
  }

  /* 5. Live Demo Console Tabs + Speed Chart + Temp Highlight + Scan + SMS + AT */
  var speedChartStarted = false;
  var speedChartRedraw = null;

  function initSpeedChart() {
    if (speedChartStarted) {
      if (speedChartRedraw) speedChartRedraw();
      return;
    }
    speedChartStarted = true;
    var canvas = $('speedChartCanvas');
    if (!canvas || !canvas.parentElement) return;
    var ctx = canvas.getContext('2d');
    var points = 36;
    var dl = [];
    var ul = [];
    for (var i = 0; i < points; i++) {
      dl.push(290 + Math.random() * 85);
      ul.push(44 + Math.random() * 24);
    }

    function draw() {
      var box = canvas.parentElement;
      if (!box || !box.clientWidth) return;
      var dpr = window.devicePixelRatio || 1;
      var w = box.clientWidth - 16;
      var h = box.clientHeight - 16;
      canvas.width = Math.max(200, w * dpr);
      canvas.height = Math.max(120, h * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);

      ctx.strokeStyle = 'rgba(148, 163, 184, 0.2)';
      ctx.lineWidth = 1;
      for (var g = 1; g <= 3; g++) {
        var gy = (h / 4) * g;
        ctx.beginPath();
        ctx.moveTo(0, gy);
        ctx.lineTo(w, gy);
        ctx.stroke();
      }

      var step = w / (points - 1);
      ctx.beginPath();
      ctx.moveTo(0, h);
      for (var i = 0; i < points; i++) {
        ctx.lineTo(i * step, h - (dl[i] / 420) * (h * 0.86));
      }
      ctx.lineTo(w, h);
      ctx.closePath();
      ctx.fillStyle = 'rgba(6, 182, 212, 0.16)';
      ctx.fill();

      ctx.beginPath();
      for (var j = 0; j < points; j++) {
        var y1 = h - (dl[j] / 420) * (h * 0.86);
        if (j === 0) ctx.moveTo(0, y1); else ctx.lineTo(j * step, y1);
      }
      ctx.strokeStyle = '#06b6d4';
      ctx.lineWidth = 2.5;
      ctx.stroke();

      ctx.beginPath();
      for (var k = 0; k < points; k++) {
        var y2 = h - (ul[k] / 420) * (h * 0.86);
        if (k === 0) ctx.moveTo(0, y2); else ctx.lineTo(k * step, y2);
      }
      ctx.strokeStyle = '#8b5cf6';
      ctx.lineWidth = 2;
      ctx.stroke();
    }

    speedChartRedraw = draw;
    window.addEventListener('resize', function () {
      if (!document.getElementById('demo-tab-speed').classList.contains('hidden')) draw();
    });
    draw();
    setInterval(function () {
      dl.shift();
      dl.push(285 + Math.random() * 90);
      ul.shift();
      ul.push(42 + Math.random() * 24);
      var dlEl = $('demoDlSpeed');
      var ulEl = $('demoUlSpeed');
      if (dlEl) dlEl.textContent = dl[dl.length - 1].toFixed(1);
      if (ulEl) ulEl.textContent = ul[ul.length - 1].toFixed(1);
      var pane = document.getElementById('demo-tab-speed');
      if (pane && !pane.classList.contains('hidden')) draw();
    }, 1000);
  }

  function initDemoTabs() {
    var btns = Array.prototype.slice.call(document.querySelectorAll('.demo-tab-btn'));
    var panes = document.querySelectorAll('.demo-tab-pane');
    var tabsBar = document.querySelector('.demo-tabs-bar');

    function activateTab(btn, focusTab) {
      var id = btn.getAttribute('data-tab');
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
        if (id === 'speed') initSpeedChart();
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
        showToast(tile.getAttribute('data-label') + '：' + tile.getAttribute('data-temp'));
      });
    });

    var scanBtn = $('simScanBtn');
    if (scanBtn) scanBtn.addEventListener('click', function () {
      scanBtn.disabled = true;
      scanBtn.textContent = '扫频中...';
      setTimeout(function () {
        scanBtn.disabled = false;
        scanBtn.textContent = '快速扫频';
        showToast('扫频完成：已刷新周边 3 个 4G/5G 小区');
      }, 700);
    });

    document.querySelectorAll('.lock-cell-btn').forEach(function (btn) {
      btn.addEventListener('click', function () {
        var band = btn.getAttribute('data-band');
        var pci = btn.getAttribute('data-pci');
        var arfcn = btn.getAttribute('data-arfcn');
        $('lockTargetText').textContent = '频段 ' + band + ' · PCI ' + pci + ' · 频点 ' + arfcn;
        $('lockModal').classList.remove('hidden');
      });
    });
    var lockConfirm = $('lockConfirmBtn');
    if (lockConfirm) lockConfirm.addEventListener('click', function () {
      closeModal('lockModal');
      showToast('已模拟下发 AT 锁频指令并更新状态');
    });

    var smsNewBtn = $('smsNewBtn');
    if (smsNewBtn) smsNewBtn.addEventListener('click', function () {
      $('smsModal').classList.remove('hidden');
    });
    var smsSendBtn = $('smsSendBtn');
    if (smsSendBtn) smsSendBtn.addEventListener('click', function () {
      var to = $('smsToInput').value.trim();
      var body = $('smsBodyInput').value.trim();
      if (!to || !body) {
        showToast('请填写收件人与短信内容');
        return;
      }
      var list = $('smsList');
      if (list) {
        var item = document.createElement('div');
        item.className = 'sms-item';
        item.innerHTML =
          '<div class="sms-avatar" style="background:var(--brand-soft);color:var(--brand-ink);">发</div>' +
          '<div class="sms-body">' +
          '<div class="sms-meta"><strong>发送至 ' + escapeHtml(to) + '</strong><span>刚刚 · UCS2 PDU</span></div>' +
          '<p class="sms-text">' + escapeHtml(body) + '</p>' +
          '</div>';
        list.insertBefore(item, list.firstChild);
      }
      $('smsBodyInput').value = '';
      closeModal('smsModal');
      showToast('已模拟通过 UCS2 PDU 发送至 ' + to);
    });

    function runAtCommand(raw) {
      var cmd = String(raw || '').trim();
      if (!cmd) return;
      var out = $('terminalOutput');
      if (!out) return;
      var stamp = new Date().toTimeString().slice(0, 8);
      var cmdEl = document.createElement('div');
      cmdEl.className = 'term-cmd';
      cmdEl.innerHTML = '[' + stamp + '] <span>' + escapeHtml(cmd) + '</span>';
      out.appendChild(cmdEl);

      var reply = AT_RESPONSES[cmd.toUpperCase()] || 'OK';
      setTimeout(function () {
        var resEl = document.createElement('div');
        resEl.className = 'term-res';
        resEl.textContent = reply;
        out.appendChild(resEl);
        out.scrollTop = out.scrollHeight;
      }, 180);
    }

    var atInput = $('terminalInput');
    var atSend = $('terminalSendBtn');
    var atClear = $('terminalClearBtn');
    if (atSend && atInput) {
      atSend.addEventListener('click', function () {
        runAtCommand(atInput.value);
        atInput.value = '';
      });
      atInput.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') {
          runAtCommand(atInput.value);
          atInput.value = '';
        }
      });
    }
    if (atClear) atClear.addEventListener('click', function () {
      var out = $('terminalOutput');
      if (out) out.innerHTML = '<div class="term-ok">[SYSTEM] 终端输出已清空，等待下一条 AT 指令。</div>';
    });
    document.querySelectorAll('.quick-at-btn').forEach(function (btn) {
      btn.addEventListener('click', function () { runAtCommand(btn.getAttribute('data-cmd')); });
    });
  }

  function closeModal(id) {
    var el = $(id);
    if (el) el.classList.add('hidden');
  }
  window.closeModalById = closeModal;

  /* 6. Gallery Filter & Lightbox */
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
      card.className = 'glass-card glass-card-hover gallery-item';
      card.setAttribute('tabindex', '0');
      card.setAttribute('role', 'button');
      card.setAttribute('aria-label', '预览大图：' + item.title);
      card.innerHTML =
        '<div class="gallery-thumb"><img src="' + item.src + '" alt="' + escapeHtml(item.title) + '" loading="lazy"></div>' +
        '<div class="gallery-caption">' +
        '<div><h4>' + escapeHtml(item.title) + '</h4><p>' + escapeHtml(item.desc) + '</p></div>' +
        '<span class="gallery-zoom">放大 &rarr;</span>' +
        '</div>';
      card.addEventListener('click', function () { openLightbox(idx); });
      card.addEventListener('keydown', function (e) {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          openLightbox(idx);
        }
      });
      grid.appendChild(card);
    });
  }

  function openLightbox(idx) {
    if (!currentGalleryList.length) return;
    currentLightboxIndex = (idx + currentGalleryList.length) % currentGalleryList.length;
    var item = currentGalleryList[currentLightboxIndex];
    if (!item) return;
    $('lightboxImg').src = item.src;
    $('lightboxImg').alt = item.title;
    $('lightboxCaption').textContent = item.title + ' — ' + item.desc;
    $('lightboxModal').classList.remove('hidden');
  }

  function closeLightbox() {
    var modal = $('lightboxModal');
    if (modal) modal.classList.add('hidden');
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

    var prev = $('lbPrevBtn');
    var next = $('lbNextBtn');
    var close = $('lbCloseBtn');
    var modal = $('lightboxModal');
    if (prev) prev.addEventListener('click', function (e) {
      e.stopPropagation();
      openLightbox(currentLightboxIndex - 1);
    });
    if (next) next.addEventListener('click', function (e) {
      e.stopPropagation();
      openLightbox(currentLightboxIndex + 1);
    });
    if (close) close.addEventListener('click', function (e) { e.stopPropagation(); closeLightbox(); });
    if (modal) modal.addEventListener('click', function (e) {
      if (e.target === modal) closeLightbox();
    });

    var touchStartX = null;
    if (modal) {
      modal.addEventListener('touchstart', function (e) {
        if (e.touches && e.touches.length) touchStartX = e.touches[0].clientX;
      }, { passive: true });
      modal.addEventListener('touchend', function (e) {
        if (touchStartX == null || !e.changedTouches || !e.changedTouches.length) return;
        var dx = e.changedTouches[0].clientX - touchStartX;
        if (Math.abs(dx) > 48) openLightbox(currentLightboxIndex + (dx < 0 ? 1 : -1));
        touchStartX = null;
      }, { passive: true });
    }
  }

  /* 7. Install Tabs, Copy & Global Modal / Keyboard Controls */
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
        copyText(text, '命令已复制到剪贴板');
        if (copyBtn.getAttribute('data-copy-labeling') !== '1') {
          copyBtn.setAttribute('data-copy-labeling', '1');
          var orig = copyBtn.textContent;
          copyBtn.textContent = '已复制';
          setTimeout(function () {
            copyBtn.textContent = orig;
            copyBtn.removeAttribute('data-copy-labeling');
          }, 1600);
        }
      }
      var closeBtn = e.target.closest ? e.target.closest('[data-close-modal]') : null;
      if (closeBtn) closeModal(closeBtn.getAttribute('data-close-modal'));
    });

    ['lockModal', 'smsModal'].forEach(function (id) {
      var el = $(id);
      if (el) el.addEventListener('click', function (e) {
        if (e.target === el) closeModal(id);
      });
    });

    window.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') {
        setZen(false);
        setPanelOpen(false);
        closeLightbox();
        closeModal('lockModal');
        closeModal('smsModal');
        var mobileBtn = $('mobileNavToggle');
        var mobileNav = $('mobileNav');
        if (mobileNav && mobileNav.classList.contains('open') && mobileBtn) {
          mobileNav.classList.remove('open');
          mobileBtn.setAttribute('aria-expanded', 'false');
        }
        return;
      }
      var lb = $('lightboxModal');
      if (!lb || lb.classList.contains('hidden')) return;
      if (e.key === 'ArrowLeft') { e.preventDefault(); openLightbox(currentLightboxIndex - 1); }
      if (e.key === 'ArrowRight') { e.preventDefault(); openLightbox(currentLightboxIndex + 1); }
    });
  }

  /* 8. GitHub Stars & Release Language-pack / Checksum Enhancement */
  function initGithubStars() {
    fetch(REPO_API)
      .then(function (r) {
        if (!r.ok) throw new Error('HTTP ' + r.status);
        return r.json();
      })
      .then(function (data) {
        if (data && typeof data.stargazers_count === 'number') {
          var el = $('githubStarCount');
          if (el) el.textContent = String(data.stargazers_count);
        }
      })
      .catch(function () {});
  }

  function applyDownloadChannel(channel) {
    currentChannel = channel === 'acg2' ? 'acg2' : 'direct';
    document.querySelectorAll('a[href*="/releases/download/"]').forEach(function (a) {
      var raw = a.getAttribute('data-raw-url');
      if (!raw) {
        raw = a.getAttribute('href');
        a.setAttribute('data-raw-url', raw);
      }
      a.setAttribute('href', currentChannel === 'acg2' ? ACG2_PREFIX + raw : raw);
    });
    document.querySelectorAll('.dl-ch-btn').forEach(function (b) {
      var on = b.getAttribute('data-dl-channel') === currentChannel;
      b.classList.toggle('active', on);
      b.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
  }

  function findAssetUrl(assets, matcher) {
    for (var i = 0; i < assets.length; i++) {
      if (matcher(assets[i].name)) return assets[i].browser_download_url;
    }
    return '';
  }

  function buildReleaseExtras(data) {
    var tag = String(data.tag_name || 'v2.4.6');
    var assets = Array.isArray(data.assets) ? data.assets : [];
    document.querySelectorAll('.rel-card[data-arch]').forEach(function (card) {
      var arch = card.getAttribute('data-arch');
      var box = card.querySelector('.rel-extra-assets');
      if (!box) return;
      var items = [
        { label: '标准中文包 .ipk', url: findAssetUrl(assets, function (n) { return n.indexOf(arch + '-luci-i18n-mt5700-zh-cn_') === 0 && n.slice(-4) === '.ipk'; }) },
        { label: '标准中文包 .apk', url: findAssetUrl(assets, function (n) { return n.indexOf(arch + '-luci-i18n-mt5700-zh-cn-') === 0 && n.slice(-4) === '.apk'; }) },
        { label: 'Deck 中文包 .ipk', url: findAssetUrl(assets, function (n) { return n.indexOf(arch + '-luci-i18n-mt5700deck-zh-cn_') === 0 && n.slice(-4) === '.ipk'; }) },
        { label: 'Deck 中文包 .apk', url: findAssetUrl(assets, function (n) { return n.indexOf(arch + '-luci-i18n-mt5700deck-zh-cn-') === 0 && n.slice(-4) === '.apk'; }) }
      ].filter(function (x) { return !!x.url; });

      if (items.length) {
        var html = '<span class="rel-i18n-title">' + escapeHtml(tag) + ' 对应中文语言包（勿与主包混淆，版本号独立）：</span><div class="rel-i18n-grid">';
        html += items.map(function (x) {
          return '<a class="rel-mini-btn" href="' + escapeHtml(x.url) + '" target="_blank" rel="noopener noreferrer">' + escapeHtml(x.label) + '</a>';
        }).join('') + '</div>';
        box.innerHTML = html;
      }
    });

    var metaBox = $('releaseMetaLinks');
    if (metaBox) {
      var metaLinks = [];
      ['SHA256SUMS', 'ARCH-GUIDE.txt'].forEach(function (name) {
        var u = findAssetUrl(assets, function (n) { return n === name; });
        if (u) metaLinks.push('<a class="rel-meta-link" href="' + escapeHtml(u) + '" target="_blank" rel="noopener noreferrer">' + name + '</a>');
      });
      metaBox.innerHTML = metaLinks.join('');
    }
    applyDownloadChannel(currentChannel);
  }

  function initReleaseEnhancements() {
    document.querySelectorAll('.dl-ch-btn').forEach(function (btn) {
      btn.addEventListener('click', function () {
        applyDownloadChannel(btn.getAttribute('data-dl-channel'));
        showToast(currentChannel === 'acg2' ? '已启用 ACG2 加速下载链接' : '已恢复 GitHub 官方直连链接');
      });
    });

    var tagEl = $('latestReleaseTag');
    var tag = tagEl ? tagEl.textContent.trim() : 'v2.4.6';
    if (!/^v\d+\.\d+\.\d+$/.test(tag)) tag = 'v2.4.6';
    var statusEl = $('releaseAssetsStatus');

    try {
      var raw = sessionStorage.getItem(REL_CACHE_KEY);
      if (raw) {
        var cached = JSON.parse(raw);
        if (cached && cached.tag === tag && Array.isArray(cached.data && cached.data.assets) && Date.now() - cached.ts < REL_CACHE_TTL) {
          buildReleaseExtras(cached.data);
          if (statusEl) statusEl.textContent = '已载入 ' + tag + ' 中文语言包与校验文件链接（缓存）';
          return;
        }
      }
    } catch (e) {}

    fetch(REPO_API + '/releases/tags/' + encodeURIComponent(tag), {
      headers: { Accept: 'application/vnd.github+json' }
    })
      .then(function (r) {
        if (!r.ok) throw new Error('HTTP ' + r.status);
        return r.json();
      })
      .then(function (data) {
        buildReleaseExtras(data);
        try {
          sessionStorage.setItem(REL_CACHE_KEY, JSON.stringify({ tag: tag, ts: Date.now(), data: data }));
        } catch (e) {}
        if (statusEl) statusEl.textContent = '已同步 ' + tag + ' 中文语言包与校验文件直达链接';
      })
      .catch(function () {
        if (statusEl) statusEl.textContent = '云端补充链接拉取失败，上方静态主包链接可直接使用';
      });
  }

  document.addEventListener('DOMContentLoaded', function () {
    initTheme();
    initWallpaperControls();
    initHeaderAndNav();
    initMascot();
    initDemoTabs();
    initGallery();
    initInstallAndGlobal();
    initGithubStars();
    initReleaseEnhancements();
  });
})();
