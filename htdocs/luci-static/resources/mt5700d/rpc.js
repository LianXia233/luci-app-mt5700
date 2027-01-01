// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require baseclass';
'require mt5700d/compat';
'require mt5700d/parse';
'require rpc';
/* global L */
/**
 * AT LuCI RPC 客户端。
 *
 * 传输链路（LuCI RPC，无 WebSocket）：
 *   LuCI JS → L.rpc.declare('mt5700.at'/'mt5700.events') → rpcd → ucode 插件
 *   （/usr/share/rpcd/ucode/mt5700.uc）→ Rust 后端（ubus 对象 mt5700d）
 *
 * 语义兼容：
 * - sendCommand(cmd) → {success,data,error,cause}，保持 FIFO 顺序（RPC 逐条应答，前端仍串行化）
 *   cause 一路来自三个层次：前端本地拦截（not-connected / circuit-open）、
 *   ucode 对后端的 nc 硬超时（timeout / no-nc / not-listening / no-reply / spawn-failed）、
 *   Rust 侧的 AT 执行结果（timeout = 模组静默或排队预算耗尽；缺省 = 模组回了 ERROR）
 * - subscribe/unsubscribe：事件轮询拉取增量（RPC 为请求-响应模型）。订阅者收到的事件类型：
 *   urc_data（由 raw_data 文本解析而来）/ new_sms / incoming_call / pdcp_data / memory_full / cellscan
 * - 认证：LuCI 登录态由 rpcd 会话/ACL 保证；UCI ubus_auth_key 由 ucode 代理附加，
 *   页面无需输入密钥（与外部 WebSocket 的 websocket_auth_key 相互独立）
 */

// rpcd 对象 mt5700 的方法声明（与 root/usr/share/rpcd/ucode/mt5700.uc 对应）
var rpcAt = L.rpc.declare({
	object: 'mt5700',
	method: 'at',
	params: ['cmd'],
	expect: {}
});

/*
 * 批量 AT 查询：一次 RPC 送达多条约只读命令，按序执行、按序返回。
 *
 * 存在的理由（实机测得）：单条 `at` 调用的桥开销是 17ms（ucode 写临时文件
 * + fork nc + rpcd 往返），status 页一轮 25 条命令就白付 400ms 以上。
 * 合批后一轮只付一次桥开销，AT 通道仍然是单通道串行（互斥语义不变）。
 *
 * 返回 { success, items: [{cmd, success, data|error|cause, at_ms}] }；
 * 批量整体失败（后端不可用 / 熔断）时 success 为 false，调用方退回逐条发送。
 */
var rpcAtBatch = L.rpc.declare({
	object: 'mt5700',
	method: 'batch',
	params: ['cmds'],
	expect: {}
});

var rpcEvents = L.rpc.declare({
	object: 'mt5700',
	method: 'events',
	params: ['since'],
	expect: {}
});

/*
 * 语义化短信接口。
 *
 * 与 `at` 透传的根本差别：一个动作 = 后端一次事务（全程独占通道、享有最高
 * 优先级），而不是前端连发几条各自排队的 AT 命令。多步骤流程（发送要
 * CMGF→CSCA→CMGS×N，批量删除要 CMGD×N）因此不会被后台巡检从中间插进来。
 *
 * params 里每一项都是数据而非命令片段，ucode 侧逐项取值，不存在 AT 注入面。
 */
var rpcSms = L.rpc.declare({
	object: 'mt5700',
	method: 'sms',
	/* 末尾三个是本地归档动作用的：
	 *   number —— 会话号码；items —— [{direction,content,time}]；all —— 清空全部。
	 * 未传的项由 LuCI 省略（undefined 不进 JSON），不会触发 rpcd 的类型校验。 */
	params: ['action', 'destination', 'message', 'smsc', 'mem', 'indices', 'session_id', 'ttl_ms', 'dedup_key', 'enable', 'number', 'items', 'all'],
	expect: {}
});

/*
 * 接口累计字节数（实时速率数据源）。
 * 由 mt5700.uc 的 netrate 方法直接读 /sys/class/net/<dev>/statistics/，
 * 全程不下发任何 AT 命令，不占用 AT 通道、不干扰模组。
 * 返回 {success, device, rx_bytes, tx_bytes}，速率由调用方按采样差计算。
 */
/*
 * 手动锁频原子事务：形参顺序必须与 mt5700.uc 的 lock_freq.args 严格一致。
 * 一个动作 = 后端单次独占事务（CFUN=0 → 锁频 → CFUN=1 → 回读核验 + 失败回滚），
 * 前端不再逐条发 CFUN，避免 2s 超时、后台插队与吞掉回滚结果。
 */
var rpcLockFreq = L.rpc.declare({
	object: 'mt5700',
	method: 'lock_freq',
	params: ['kind', 'type', 'mobility', 'bands', 'arfcns', 'scs_types', 'pcis', 'toggle_airplane'],
	expect: {}
});

var rpcNetRate = L.rpc.declare({
	object: 'mt5700',
	method: 'netrate',
	params: ['device'],
	expect: {}
});

/*
 * 使用量控制：reset（清零，含落盘文件）/ persist_on / persist_off /
 * set_reset_day（改自动清零日 = 每月几号）。
 * 使用量由 Rust 后端常驻采样统计，与浏览器是否打开无关。
 */
var rpcUsage = L.rpc.declare({
	object: 'mt5700',
	method: 'usage',
	params: [],
	expect: {}
});

var rpcUsageCtl = L.rpc.declare({
	object: 'mt5700',
	method: 'usage_ctl',
	/* 第二个参数必须叫 `day`（单日，1~31），与 ucode 的 args 声明
	 * `{action, day}` 和后端 usage_ctl 的 `params.day` 三处同名。
	 * 曾写成 `days`：LuCI 按名字组装请求，字面量 `days` 不会出现在
	 * args 里，ucode 那边 `int(getStr(a,'day'))` 恒为 0，
	 * 「每月几号自动清零」永远是默认 1 号 —— 而界面上改完没有任何报错。 */
	/* source 只在 set_source 时有效；LuCI 按名字组装请求，undefined 项会被省略 */
	params: ['action', 'day', 'source'],
	expect: {}
});

/*
 * 模组 USB 链路速率（自动识别数据源）。
 * 由 mt5700.uc 的 usb 方法直接读 sysfs 下 USB 设备的 speed 节点，
 * 全程不下发任何 AT 命令，不占用 AT 通道、不干扰模组。
 * 返回 {success, speed_mbps, product, version}，速度单位 Mbps（如 5000 = USB 3.0）。
 */
var rpcUsb = L.rpc.declare({
	object: 'mt5700',
	method: 'usb',
	params: [],
	expect: {}
});

function withTimeout(p, ms, msg) {
	var timer = null;
	var t = new Promise(function (resolve, reject) {
		timer = setTimeout(function () { reject(new Error(msg || '请求超时')); }, ms);
	});
	/* 无论哪边先赢都清掉定时器：不清的话每个请求都留一个最长 16s 的
	 * 活定时器，高频轮询下白白堆积，页面卸载后还在跑。 */
	return Promise.race([p, t]).then(function (v) {
		clearTimeout(timer);
		return v;
	}, function (e) {
		clearTimeout(timer);
		throw e;
	});
}

function ATClient() {
	this.connected = false;
	this.commandTimeout = 16000;
	/* 探活超时：略大于 ucode 的 15s 硬超时，避免提前掐断后端结论 */
	this.healthTimeout = 16000;
	this.subscribers = [];            // 推送订阅者
	this.stateCallbacks = [];
	this.state = 'idle';
	this.error = null;
	this.commandQueue = Promise.resolve();
	this.pollTimer = null;
	this.pollInterval = 1500;         // 事件轮询间隔（毫秒）
	this.eventSeq = 0;
	this.firstPoll = true;
	/* 事件轮询在途守卫：上一轮还没回来时跳过本轮，避免响应乱序
	 * 到达把 eventSeq 拉回旧值（重放已处理过的事件）。 */
	this.pollInFlight = false;
	/* 连续轮询超时计数：偶发超时等下一轮，连续 3 次才降级重连。 */
	this.pollTimeouts = 0;
	/* 降级自动重连定时器与尝试次数（由 scheduleReconnect 维护，必须初始化，
	 * 否则 clearTimeout(undefined) 虽然无害，但 reconnectAttempts 累加会 NaN） */
	this.reconnectTimer = null;
	this.reconnectAttempts = 0;
	/* 命令熔断器：连续失败 failThreshold 次后开闸 circuitCooldownMs，
	 * 期间 sendCommand 立即返回，不再消耗 16s 超时预算 */
	this.failStreak = 0;
	this.failThreshold = 3;
	this.circuitOpenUntil = 0;
	this.circuitCooldownMs = 8000;
	/* 后端可用性结论（由 healthCheck 维护，供各页面数据请求共享） */
	this.backendKnownDown = false;
	this.backendDownCause = '';
	this.backendDownError = '';
	/*
	 * 模组链路状态：后端进程在跑，但 USB 模组未插入 / 串口未探测到 / 正在重连。
	 * 与「后端未就绪」严格区分：此时 RPC 链路是通的，只是 AT 命令会快速返回
	 * cause=modem-offline。置位后 modemProbeInterval 内所有 AT 请求本地短路，
	 * 到期由 probeModem 发一条 AT+CFUN? 单探针，避免 status 页每 5s 一轮
	 * 20+ 条命令把 rpcd worker 占满（无模组拖死 LuCI 的根因）。
	 */
	this.modemOffline = false;
	this.modemOfflineError = '';
	this.modemProbeAfter = 0;
	this.modemProbeInterval = 8000;
	this.modemProbeInFlight = null;
	this.modemCallbacks = [];
	this.configReady = this.loadConfig();
}

ATClient.prototype.setConnectionState = function (state, err) {
	this.state = state;
	this.error = err || null;
	for (var i = 0; i < this.stateCallbacks.length; i++) {
		try { this.stateCallbacks[i](state, this.error); } catch (e) { /* 回调异常不影响主流程 */ }
	}
};

ATClient.prototype.isReady = function () {
	return this.connected;
};

/* ---------- 配置加载 ----------
 * 保留其副作用：确认 mt5700d 的 UCI 可读，作为 connect() 的 configReady 门闸。
 * 连接参数（端口/绑定地址/认证密钥）由 rpcd 与 ucode 代理侧消费，前端不再读取。 */

ATClient.prototype.loadConfig = function () {
	return L.uci.load('mt5700d').catch(function (err) {
		console.warn('加载 UCI 配置失败', err);
	});
};

/* ---------- 连接管理（RPC 模式下为逻辑连接） ---------- */

/*
 * 轻量探活：确认后端真的可用，而不是「假定可用」。
 *
 * 改动动机（原实现的稳定性缺陷）：
 *   原先 connect() 里直接 self.connected = true，这只是把「配置读到了」
 *   当成「后端好了」。后端没起来时，页面照样进入 connected 状态，
 *   随后每个区块的请求才逐个失败、各自报错，用户看到的是满屏报错
 *   而不是一句「服务未启动」。
 *
 * 探针选型（实机实测后确定）：用 events 而不是 netrate。
 *   - netrate 在 ucode 侧直读 /sys/class/net 的计数器，
 *     **根本不经过 Rust 后端**。实测把后端 SIGSTOP 冻结后 netrate 仍
 *     正常返回 —— 拿它探活等于没探。
 *   - events 一定会走「ucode → nc → Rust 后端」全链路，且语义最轻：
 *     只查事件环形缓冲的增量，不下发 AT、不占用 AT 通道、不干扰模组；
 *     后端不可用时 ucode 的 15s 硬超时会兜底返回。
 *
 * 三级结果，供调用方区分处理：
 *   'ok'       后端在跑且能应答
 *   'offline'  后端未运行 / 端口未监听 / 应答超时 —— 走降级，不算异常
 *   'error'    其它意外（保留给未来扩展，当前归入 offline 处理）
 *
 * 无论成败都不抛错：connect() 的契约是「永远 resolve」，
 * 由 state 回调驱动 UI 降级展示，避免调用方因未捕获 rejection 而整页卡住。
 */
ATClient.prototype.healthCheck = function () {
	var self = this;
	/*
	 * 探活预算取 healthTimeout（16s），略大于 ucode 的 15s 硬超时，
	 * 让 ucode 的明确结论先到达，而不是被前端提前掐断。
	 * 之前用过 3s，会把「刚启动、正在做首次串口探测」的正常后端
	 * 误判成未就绪，导致页面无谓降级。
	 */
	/* 探活只关心「后端是否应答」，不需要事件载荷。传已消费游标 eventSeq 只取增量，
	 * 避免每次探活都把 ringlog 全量事件拉回来（healthCheck 不推进游标，与 pollEvents 并发安全）。 */
	return withTimeout(rpcEvents(this.eventSeq), self.healthTimeout, 'HEALTH_TIMEOUT').then(function (resp) {
		resp = resp || {};
		/* ucode 在端口未监听 / 缺 nc / 超时 时都会带 cause 字段并置 success=false */
		if (resp.success === false) {
			self.markBackendDown(resp.cause, resp.error);
			return { status: 'offline', error: resp.error || 'Rust 后端未就绪', cause: resp.cause || '' };
		}
		self.markBackendUp();
		/* events 正常应答形如 { events: [...], seq: N, modem_connected: bool }；
		 * 只要拿到对象就说明后端活了。modem_connected=true 时顺手清除无模组标记
		 * （重连/恢复后不等下一轮命令就能退出降级）；false 不直接判离线，
		 * 避免后端刚启动、串口还在探测的瞬间误报「未检测到模组」。 */
		if (resp.modem_connected === true) self.noteModemOnline();
		return { status: 'ok' };
	}).catch(function (err) {
		var msg = (err && err.message) || '探活失败';
		if (msg === 'HEALTH_TIMEOUT') {
			self.markBackendDown('timeout', null);
			return { status: 'offline', error: '后端响应超时，可能正在启动或已卡住', cause: 'timeout' };
		}
		self.markBackendDown('error', msg);
		return { status: 'offline', error: msg, cause: 'error' };
	});
};

/*
 * 后端可用性标记。用于让所有页面的数据请求共享同一份结论，
 * 避免「探活说离线、数据请求说在线」这种自相矛盾的状态。
 */
ATClient.prototype.markBackendDown = function (cause, error) {
	this.backendKnownDown = true;
	this.backendDownCause = cause || '';
	this.backendDownError = error || '';
};

ATClient.prototype.markBackendUp = function () {
	this.backendKnownDown = false;
	this.backendDownCause = '';
	this.backendDownError = '';
};

/* ---------- 模组在线状态（无模组降级） ---------- */

ATClient.prototype.isModemOffline = function () {
	return !!this.modemOffline;
};

ATClient.prototype.modemOfflineText = function () {
	return this.modemOfflineError || '未检测到模组：USB 模组未连接，或 AT 通道正在重连';
};

ATClient.prototype.emitModemState = function () {
	for (var i = 0; i < this.modemCallbacks.length; i++) {
		try { this.modemCallbacks[i](this.modemOffline, this.modemOfflineError); } catch (e) { /* 回调异常不影响主流程 */ }
	}
};

ATClient.prototype.onModemStateChange = function (cb) {
	if (this.modemCallbacks.indexOf(cb) < 0) this.modemCallbacks.push(cb);
	cb(this.modemOffline, this.modemOfflineError);
};

ATClient.prototype.offModemStateChange = function (cb) {
	var i = this.modemCallbacks.indexOf(cb);
	if (i >= 0) this.modemCallbacks.splice(i, 1);
};

ATClient.prototype.noteModemOffline = function (error) {
	var was = this.modemOffline;
	this.modemOffline = true;
	if (error) this.modemOfflineError = String(error);
	this.modemProbeAfter = Date.now() + this.modemProbeInterval;
	if (!was) this.emitModemState();
};

ATClient.prototype.noteModemOnline = function () {
	var was = this.modemOffline;
	this.modemOffline = false;
	this.modemOfflineError = '';
	this.modemProbeAfter = 0;
	if (was) this.emitModemState();
};

/*
 * 连接（RPC 模式下为逻辑连接）。
 *
 * 设计要点：**乐观放行 + 后台探活**，而不是「先探活再决定」。
 *
 * 为什么不能先探活再放行：
 *   后端半死（进程在但卡住）时探活要等满 ucode 的 15s 硬超时，
 *   而所有 10 个页面都在 page() 里 await connect()，
 *   等于每个页面首屏都白白多等 15s —— 这恰恰违背了本次优化目标。
 *
 * 现在的语义：
 *   1. 配置就绪即乐观置 connected='true 并立即 resolve，
 *      页面马上开始加载数据（正常场景零额外延迟）；
 *   2. 探活在后台同时跑：
 *        - 成功  -> 什么也不做（已处于 connected）；
 *        - 失败  -> 置 'degraded' 并派发 state 回调，
 *                   各页面据此弹出「后端未就绪」提示条；
 *                   同时启动退避重连，恢复后自动刷新。
 *   3. 若首个数据请求先于探活返回错误，sendCommand 里的熔断
 *      会把 failStreak 累起来；探活结论到达时二者自然一致。
 *
 * 这样「后端正常」时零开销，「后端异常」时也不额外拖延首屏。
 */
ATClient.prototype.connect = function () {
	if (this.isReady() && this.state !== 'degraded') {
		this.setConnectionState('connected');
		return Promise.resolve(true);
	}
	var self = this;
	var wasDegraded = (this.state === 'degraded' || this.state === 'error');
	this.setConnectionState('connecting');
	return this.configReady.then(function () {
		/*
		 * 乐观放行仅在「首次连接」时使用；从降级态重连时**不**乐观放行。
		 *
		 * 实测问题：若重连也乐观置 connected，时间线会变成
		 *   degraded → connecting → connected → degraded → connecting → ...
		 * 每 3s 一轮，页面的提示条被反复移除/恢复，用户看到闪烁，
		 * 而且每次都会白跑一轮数据请求。因此降级期重连改为
		 * 「先探活、拿到结论再定状态」，这样状态只会在真正恢复时翻转。
		 */
		if (!wasDegraded) {
			self.connected = true;
			self.firstPoll = true;
			self.pollTimeouts = 0;
			self.reconnectAttempts = 0;
			if (self.reconnectTimer) {
				clearTimeout(self.reconnectTimer);
				self.reconnectTimer = null;
			}
			self.failStreak = 0;
			self.circuitOpenUntil = 0;
			self.setConnectionState('connected');
			if (self.subscribers.length) self.startPolling();
		}

		/* 探活：首次连接时后台跑（不阻塞首屏）；重连时前台跑（决定状态）。 */
		var hc = self.healthCheck().then(function (res) {
			if (!res || res.status !== 'ok') {
				self.connected = false;
				self.stopPolling();
				self.setConnectionState('degraded', res.error || 'Rust 后端未就绪');
				if (!self.reconnectTimer) self.scheduleReconnect();
			} else if (wasDegraded) {
				/* 重连成功：清熔断、恢复状态 */
				self.connected = true;
				self.firstPoll = true;
				self.pollTimeouts = 0;
				self.reconnectAttempts = 0;
				self.failStreak = 0;
				self.circuitOpenUntil = 0;
				if (self.reconnectTimer) {
					clearTimeout(self.reconnectTimer);
					self.reconnectTimer = null;
				}
				self.setConnectionState('connected');
				if (self.subscribers.length) self.startPolling();
			}
			return res;
		});

		if (wasDegraded) {
			/* 重连：等探活结论，让状态翻转只在真有结果时发生 */
			return hc.then(function () { return self.connected; });
		}
		/* 首次连接：立即放行，探活在后台继续 */
		return true;
	}).catch(function (err) {
		/* 配置加载等意外：仍然放行，避免整页不可用；
		 * 数据请求自身会失败并由熔断处理。 */
		console.warn('连接初始化异常', err);
		self.connected = true;
		self.setConnectionState('connected');
		return true;
	});
};

/*
 * 降级期的自动重连（指数退避，5s 起、上限 60s）。
 * 与 pollEvents 失败后的重连共用同一入口，避免出现两条独立的
 * 定时器互相叠加（旧的 bug：pollEvents 里 setTimeout(reconnect, 3000)
 * 与页面自身轮询同时跑，重连风暴）。
 *
 * 退避起点取 5s：ucode 侧的熔断窗口是 15s，探活最坏 15s，
 * 若重连间隔比这个还短，会出现「上一轮探活还没结束、下一轮已经开始」
 * 的叠加，实测表现为状态每 3s 抖动一次、页面提示条闪烁。
 * 5s 起步 + 每轮 +5s 能保证上一轮结论先落地。
 */
ATClient.prototype.scheduleReconnect = function () {
	var self = this;
	if (this.reconnectTimer) return;
	this.reconnectAttempts = (this.reconnectAttempts || 0) + 1;
	var delay = Math.min(5000 * this.reconnectAttempts, 60000);
	this.reconnectTimer = setTimeout(function () {
		self.reconnectTimer = null;
		/* 降级态下重新走一次探活；成功则由 connect() 内部恢复 */
		if (!self.connected) {
			self.connect().catch(function () { /* connect 自身不 reject，这里只兜底 */ });
		}
	}, delay);
};

/* ---------- 事件轮询 ---------- */
ATClient.prototype.startPolling = function () {
	var self = this;
	if (this.pollTimer) return;
	this.pollTimer = setInterval(function () { self.pollEvents(); }, this.pollInterval);
};

ATClient.prototype.stopPolling = function () {
	if (this.pollTimer) { clearInterval(this.pollTimer); this.pollTimer = null; }
};

ATClient.prototype.pollEvents = function () {
	var self = this;
	if (!this.connected || this.pollInFlight) return;
	this.pollInFlight = true;
	withTimeout(rpcEvents(this.eventSeq), 6000, '事件轮询超时').then(function (resp) {
		self.pollInFlight = false;
		self.pollTimeouts = 0;
		if (!self.connected) return;
		resp = resp || {};
		var seq = typeof resp.seq === 'number' ? resp.seq : self.eventSeq;
		var events = Array.isArray(resp.events) ? resp.events : [];
		/* 在途守卫保证响应按序到达，seq 回退只可能来自后端重启
		 * （环形缓冲已空），接受回退才能重新对齐新进程的事件流。 */
		self.eventSeq = seq;
		if (resp.modem_connected === true) self.noteModemOnline();
		if (self.firstPoll) {
			// 首次连接只对齐序号，不重放服务启动前的事件（与事件流语义一致）
			self.firstPoll = false;
			return;
		}
		for (var i = 0; i < events.length; i++) {
			self.handlePush(events[i]);
		}
	}).catch(function (err) {
		self.pollInFlight = false;
		if (!self.connected) return;
		if (err && err.message === '事件轮询超时') {
			/* 偶发超时等下一轮；连续 3 次（约 4.5s+）说明后端真的
			 * 冻住了，不能永远不降级——命令熔断器只管 sendCommand，
			 * 轮询自己也要有出口。 */
			self.pollTimeouts += 1;
			if (self.pollTimeouts < 3) return;
		}
		self.setConnectionState('error', 'RPC 调用失败: ' + (err.message || err));
		self.connected = false;
		self.stopPolling();
		/* 统一经由 scheduleReconnect 走指数退避重连，不再自带一个
		 * 固定 3s 的独立定时器（与原 connect 里的重连定时器叠加时
		 * 会造成重连风暴）。 */
		self.scheduleReconnect();
	});
};

ATClient.prototype.handlePush = function (ev) {
	if (!ev || typeof ev.type !== 'string') return;
	if (ev.type === 'raw_data' && typeof ev.data === 'string') {
		this.dispatchRawData(ev.data, ev.at_ms);
		return;
	}
	if (['incoming_call', 'new_sms', 'pdcp_data', 'memory_full', 'cellscan', 'urc_data'].indexOf(ev.type) >= 0) {
		this.emitPush({ success: true, type: ev.type, data: ev.data });
	}
};

/* ---------- 命令发送（RPC，逐条独立应答） ---------- */

/*
 * 超时预算说明（对应「AT 终端只有 ATI 有回复」的修复）：
 * 后端把「排队等空闲通道」与「等模组应答」拆成了两段独立预算
 * （QUEUE_WAIT_TIMEOUT 8s + COMMAND_TIMEOUT 2s + 余量 3s），最坏耗时约 13s。
 * 前端若仍用 8s，会在后端真正返回结果之前先报「命令执行超时」，
 * 把「模组无响应」和「后端还在排队」混为一谈。故前端放宽到 16s，
 * 留出网络与 rpcd 代理余量（ucode 通道 15s），让用户看到后端给出的准确原因。
 */
/*
 * 发一条 AT 命令。
 *
 * timeoutMs 可选：仅少数命令需要比默认 16s 更长的预算（目前只有短信提交）。
 * 默认值与 ucode 的 nc 硬超时（15s）配套，不能全局调大 —— 那样后端真挂掉时
 * 每条命令都要白等更久，整页的失败反馈会变得很迟钝。
 */
ATClient.prototype.sendCommand = function (command, timeoutMs, retried) {
	var self = this;
	/*
	 * 真正的执行体：**不重入命令队列**。
	 * sms_busy 的退避重试必须直接调它 —— 若再走一遍 sendCommand，重试会被
	 * 排到当前尚未完结的队列环节后面：当前环节等重试的结果，重试等当前
	 * 环节让出队列，互相等待，整条命令队列永久死锁（后续所有命令无响应）。
	 */
	var exec = function (wasRetried) {
		/*
		 * 不可用判据用 state 而不是 connected：
		 * connect() 已改为「乐观放行」，connected 初始就是 true，
		 * 只有探活结论到达后 state 才是权威状态。若这里只看 connected，
		 * 降级态下仍会照常发请求，继续占用 rpcd worker ——
		 * 这正是实测中「后端冻结时浏览器报 XHR 超时」的直接原因。
		 */
		if (self.state === 'degraded' || self.state === 'error' || self.state === 'disconnected') {
			return Promise.resolve({
				success: false,
				error: self.error || '未连接到调制解调器',
				cause: 'not-connected'
			});
		}
		/* 熔断：连续失败到阈值后，短期内直接快速失败，
		 * 不再逐条把 16s 超时预算耗完。
		 *
		 * 动机（原实现的稳定性缺陷）：原先每条命令都独立超时、彼此
		 * 不共享失败记忆。模组掉线时，页面里 20 条串行 AT 会一条一条
		 * 各等 16s，用户要等 4 分钟以上才看到全部失败——
		 * 而实际上第 3 条失败时就已经能断定「通道不可用了」。
		 *
		 * 注意：熔断只针对**连续失败**，任何一次成功都会清零计数，
		 * 因此不会影响正常的偶发抖动。
		 */
		if (self.circuitOpenUntil > Date.now()) {
			var wait = Math.ceil((self.circuitOpenUntil - Date.now()) / 1000);
			return Promise.resolve({
				success: false,
				error: 'AT 通道连续失败，已暂停请求（约 ' + wait + 's 后自动恢复）',
				cause: 'circuit-open'
			});
		}
		/* ucode 侧的共享熔断：后端在其它请求里已确认无应答时，
		 * 这里也直接跳过，避免重复触发 15s 硬超时 */
		if (self.backendKnownDown) {
			return Promise.resolve({
				success: false,
				error: self.backendDownError || 'Rust 后端无应答，请稍后重试',
				cause: 'circuit-open'
			});
		}
		/* 已确认无模组：探测窗口内直接本地失败，连 RPC 都不发 */
		if (self.modemOffline && Date.now() < self.modemProbeAfter) {
			return Promise.resolve({
				success: false,
				error: self.modemOfflineText(),
				cause: 'modem-offline'
			});
		}
		var budget = (typeof timeoutMs === 'number' && timeoutMs > 0) ? timeoutMs : self.commandTimeout;
		return withTimeout(rpcAt(command), budget,
			'命令执行超时（模组可能正忙或正在重连，请稍后重试）').then(function (resp) {
			resp = resp || {};
			if (resp.success === false) {
				/* 模组未连接：是「无模组」而不是通道故障，不进熔断计数，
				 * 只置无模组标记并按探测窗口节流后续请求 */
				if (resp.cause === 'modem-offline') {
					self.noteModemOffline(resp.error);
					return {
						success: false,
						error: resp.error || self.modemOfflineText(),
						cause: 'modem-offline',
						at_ms: resp.at_ms
					};
				}
				/* ucode 侧熔断标记生效时，同步到前端，让后续请求立即短路 */
				if (resp.cause === 'circuit-open') {
					self.markBackendDown('circuit-open', resp.error);
				}
				/*
				 * 短信优先模式占用（后端 sms_busy: 前缀，issue #23）：
				 * 2s 退避后自动重试一次，不把「请稍后重试」抛给用户，
				 * 也不计入熔断 —— 这不是通道故障，是短信中心正在活动。
				 * 重试直接调 exec（不重入队列），仍在当前队列环节内完成，
				 * 顺序不乱，也不会与自己互相等待。
				 */
				if (!wasRetried && typeof resp.error === 'string' && resp.error.indexOf('sms_busy:') === 0) {
					return new Promise(function (resolve) {
						setTimeout(function () {
							resolve(exec(true));
						}, 2000);
					});
				}
				/* 只有携带 cause 的失败才是通道/后端层问题（timeout、no-reply 等）；
				 * 模组正常应答 ERROR（无 cause）属于业务结果，不能计入熔断——
				 * 否则飞行模式/射频关闭下几条 ERROR 就会被误判成「后端未就绪」
				 * 并弹出降级提示，而真实通道完全正常。 */
				if (resp.cause) self.noteCommandFailure(resp.cause);
				/* 失败应答同样带 at_ms（后端无条件注入）：终端要把「哪一刻发出的
				 * 命令失败了」如实写进历史，丢掉它只会让失败用例显示「时间未知」。
				 * 客户端侧失败（熔断 / 超时）没有后端时刻，保持 undefined 是刻意的。 */
				return {
					success: false,
					error: resp.error || '命令执行失败',
					cause: resp.cause,
					at_ms: resp.at_ms
				};
			}
			self.noteModemOnline();
			self.noteCommandSuccess();
			self.markBackendUp();
			/* at_ms：后端 nettime 权威时刻（NTP 优先）。要把命令应答当业务时间
			 * 展示的页面（终端回显、信号采样等）用它，不用浏览器时钟。 */
			return { success: true, data: resp.data, at_ms: resp.at_ms };
		}).catch(function (err) {
			self.noteCommandFailure('timeout');
			return { success: false, error: (err && err.message) || '命令执行失败', cause: 'timeout' };
		});
	};
	this.commandQueue = this.commandQueue.then(function () {
		return exec(retried);
	});
	return this.commandQueue;
};

/*
 * 批量只读查询（status 页一轮取数用）。
 *
 * 与 sendCommand 的关系：**不排队**、不改动命令队列 —— 批量本身就是一次
 * 串行执行，由后端在一条连接上按序处理；再排进前端队列只会让整轮更晚开始。
 * 但会尊重整体不可用 / 熔断状态，条件与 sendCommand 完全一致。
 *
 * 返回 Promise<数组|null>：
 *   数组 —— 与入参顺序一致的 [{cmd, success, data?, error?, cause?, at_ms?}]；
 *   null —— 批量整体不可用（通道降级 / 熔断 / 超时 / RPC 失败），
 *           调用方应退回逐条 sendCommand，行为与改动前完全一致。
 * 逐条的 at_ms 是后端 nettime 权威时刻，与 sendCommand 同口径透传，
 * 调用方不得丢弃（趋势图横轴等业务时间依赖它，丢了只能退化成序号占位）。
 *
 * 预算取 24000ms：ucode 侧整批硬超时是 18s，必须比它大，
 * 才能先拿到后端/桥给的明确结论（哪几条超时），而不是浏览器先 abort。
 */
ATClient.prototype.sendBatch = function (commands, timeoutMs) {
	var self = this;
	if (self.state === 'degraded' || self.state === 'error' || self.state === 'disconnected') {
		return Promise.resolve(null);
	}
	if (self.circuitOpenUntil > Date.now() || self.backendKnownDown) {
		return Promise.resolve(null);
	}
	/* 无模组探测窗口内整批短路：页面据此走离线占位，不逐条发命令 */
	if (self.modemOffline && Date.now() < self.modemProbeAfter) {
		return Promise.resolve(null);
	}
	if (!commands || !commands.length) {
		return Promise.resolve([]);
	}
	var budget = (typeof timeoutMs === 'number' && timeoutMs > 0) ? timeoutMs : 24000;
	return withTimeout(rpcAtBatch(commands), budget, '批量查询超时').then(function (resp) {
		resp = resp || {};
		if (resp.success === false || !resp.items) {
			if (resp.cause === 'modem-offline') {
				self.noteModemOffline(resp.error);
				return null;
			}
			if (resp.cause === 'circuit-open') {
				self.markBackendDown('circuit-open', resp.error);
			}
			self.noteCommandFailure(resp.cause);
			return null;
		}
		var out = [];
		var sawOffline = false;
		var offlineErr = '';
		for (var i = 0; i < resp.items.length; i++) {
			var it = resp.items[i] || {};
			if (it.cause === 'modem-offline') {
				sawOffline = true;
				if (it.error) offlineErr = it.error;
			}
			out.push({
				cmd: it.cmd || commands[i],
				success: it.success !== false,
				data: it.data,
				error: it.error,
				cause: it.cause,
				/* 逐条带上后端 nettime 时刻：批量是 status 页的取数主干，
				 * 这里吞掉 at_ms 会让下游（趋势图横轴）一律退化成序号占位。
				 * 整批超时那条没有后端应答，at_ms 保持 undefined。 */
				at_ms: it.at_ms
			});
		}
		if (sawOffline) self.noteModemOffline(offlineErr);
		else {
			self.noteModemOnline();
			self.noteCommandSuccess();
			self.markBackendUp();
		}
		return out;
	}).catch(function () {
		return null;
	});
};

/*
 * 无模组恢复探测：只发一条最轻的 AT+CFUN?，成功即清除无模组标记。
 * 返回 Promise<boolean>（是否已恢复）。探测窗口内不发请求，天然节流；
 * 即使 status 页每 5s 调一次，实际也只会约每 8~10s 打后端一次。
 */
ATClient.prototype.probeModem = function () {
	var self = this;
	if (self.state === 'degraded' || self.state === 'error' || self.state === 'disconnected') {
		return Promise.resolve(false);
	}
	if (self.circuitOpenUntil > Date.now() || self.backendKnownDown) {
		return Promise.resolve(false);
	}
	if (self.modemProbeInFlight) return self.modemProbeInFlight;
	if (self.modemOffline && Date.now() < self.modemProbeAfter) {
		return Promise.resolve(false);
	}
	var p = withTimeout(rpcAt('AT+CFUN?'), 5000, '模组探测超时').then(function (resp) {
		self.modemProbeInFlight = null;
		resp = resp || {};
		if (resp.success === true) {
			self.noteModemOnline();
			self.noteCommandSuccess();
			self.markBackendUp();
			return true;
		}
		if (resp.cause === 'modem-offline') {
			self.noteModemOffline(resp.error);
			return false;
		}
		if (resp.cause === 'circuit-open') {
			self.markBackendDown('circuit-open', resp.error);
		}
		/* 其它失败：模组可能在线但暂未回应，不判无模组，短暂退避后再试 */
		self.modemProbeAfter = Date.now() + 4000;
		return false;
	}).catch(function () {
		self.modemProbeInFlight = null;
		self.modemProbeAfter = Date.now() + 4000;
		return false;
	});
	self.modemProbeInFlight = p;
	return p;
};

/*
 * 短信动作的默认预算（毫秒）。
 *
 * 必须与后端的预算同量级且略大（让后端先出结论）：
 *   send / purge / power —— 后端排队(10s) + 总预算(60s) = 70s，ucode 通道 72s，
 *                     前端给 75s（旧值 72s 与通道相等，会在同一瞬间掐断）
 *   delete        —— 后端排队(10s) + 每槽位一句 AT+CMGD(2s) + 回读(2s)。
 *                     槽位数由前端按 8 个一批限住（见 sms_center.js 的
 *                     SMS_DELETE_CHUNK），否则一次勾满几十条必然超预算。
 *   list / 存储类 —— 后端排队(10s) + 列表(20s)，给 42s
 *   其余          —— 走普通命令预算
 */
var SMS_ACTION_TIMEOUT_MS = {
	send: 75000,
	purge: 75000,
	delete: 42000,
	list: 42000,
	capacity: 42000,
	set_storage: 42000,
	get_smsc: 42000,
	set_smsc: 42000,
	power: 75000,
	set_ims: 42000,
	get_ims: 42000,
	/* 归档动作只读写本地文件，超时预算可以短一些 */
	store_stats: 22000,
	store_read: 22000,
	store_drop: 22000
};

/*
 * 调用一个短信动作。
 *
 * 说明：这里**不走** sendCommand 的全局命令队列 —— 短信动作的排队与互斥由
 * 后端的事务锁负责，前端再排一次只会让「后端已经在跑」的请求被额外拖延。
 * 但会尊重 AT 通道的整体不可用/熔断状态，后端挂掉时不会白白等满预算。
 */
/*
 * 锁频事务预算（严格递增且全部低于传输层天花板）：
 *   后端内部目标总预算 26s（正常窗口 13s + 恢复独享保留窗口 13s）
 *   < ubus_rpc 外层超时 28s
 *   < 前端 28.5s
 *   < ucode `ubus.connect()` 默认 30s 连接超时（conn.call 不接受超时参数）
 *   < uhttpd 默认 script_timeout 60s。
 * 因此不能像短信那样给 72s/75s —— 超过 30s 会先被 ucode 报成「后端无应答」并误开 15s 熔断。
 * 即便前端 28.5s 兜底超时先触发，后端托管事务也会继续跑完射频回滚，不会把模组留在 CFUN=0。
 */
var LOCK_FREQ_TIMEOUT_MS = 28500;

/* 调用后端锁频原子事务，原样透出 stepsDone / failedAt / failedDetail / radioRecovered。 */
ATClient.prototype.lockFreq = function (params) {
	var self = this;
	params = params || {};
	if (self.state === 'degraded' || self.state === 'error' || self.state === 'disconnected') {
		return Promise.resolve({
			success: false, error: self.error || '未连接到调制解调器',
			cause: 'not-connected', radioRecovered: false
		});
	}
	if (self.circuitOpenUntil > Date.now()) {
		return Promise.resolve({
			success: false, error: 'AT 通道连续失败，已暂停请求，请稍后重试',
			cause: 'circuit-open', radioRecovered: false
		});
	}
	if (self.backendKnownDown) {
		return Promise.resolve({
			success: false, error: self.backendDownError || 'Rust 后端无应答，请稍后重试',
			cause: 'circuit-open', radioRecovered: false
		});
	}
	if (self.modemOffline && Date.now() < self.modemProbeAfter) {
		return Promise.resolve({
			success: false, error: self.modemOfflineText(),
			cause: 'modem-offline', radioRecovered: false
		});
	}
	/* 形参顺序必须与 rpcLockFreq / mt5700.uc 的 args 声明严格一致。 */
	var req = rpcLockFreq(
		params.kind,
		params.type,
		params.mobility,
		params.bands,
		params.arfcns,
		params.scs_types,
		params.pcis,
		params.toggle_airplane
	);
	return withTimeout(req, LOCK_FREQ_TIMEOUT_MS, '锁频事务等待超时（后端回滚可能仍在执行，请稍后检查 AT+CFUN?）')
		.then(function (resp) {
			resp = resp || {};
			if (resp.cause === 'circuit-open') {
				self.markBackendDown('circuit-open', resp.error);
			}
			if (resp.success === true) {
				self.noteModemOnline();
				self.noteCommandSuccess();
				self.markBackendUp();
				return resp;
			}
			if (resp.cause === 'modem-offline') self.noteModemOffline(resp.error);
			else self.noteCommandFailure(resp.cause);
			return {
				success: false,
				error: resp.error || resp.failedDetail || '锁频应用失败',
				cause: resp.cause,
				failedAt: resp.failedAt,
				failedDetail: resp.failedDetail,
				radioRecovered: !!resp.radioRecovered,
				registered: resp.registered == null ? null : resp.registered,
				stepsDone: resp.stepsDone || [],
				commands: resp.commands || []
			};
		})
		.catch(function (err) {
			self.noteCommandFailure('timeout');
			return {
				success: false,
				error: (err && err.message) || '锁频事务失败',
				cause: 'timeout',
				radioRecovered: false
			};
		});
};

ATClient.prototype.sms = function (action, params, retried) {
	var self = this;
	params = params || {};
	if (self.state === 'degraded' || self.state === 'error' || self.state === 'disconnected') {
		return Promise.resolve({
			success: false,
			error: self.error || '未连接到调制解调器',
			cause: 'not-connected'
		});
	}
	if (self.circuitOpenUntil > Date.now()) {
		return Promise.resolve({
			success: false,
			error: 'AT 通道连续失败，已暂停请求，请稍后重试',
			cause: 'circuit-open'
		});
	}
	if (self.backendKnownDown) {
		return Promise.resolve({
			success: false,
			error: self.backendDownError || 'Rust 后端无应答，请稍后重试',
			cause: 'circuit-open'
		});
	}
	if (self.modemOffline && Date.now() < self.modemProbeAfter) {
		return Promise.resolve({
			success: false,
			error: self.modemOfflineText(),
			cause: 'modem-offline'
		});
	}
	var budget = SMS_ACTION_TIMEOUT_MS[action] || self.commandTimeout;
	/*
	 * 形参顺序必须与上面 `rpcSms` 的 params 声明、ucode 的 args 声明
	 * （也就是 JSON 键序）三者严格一致：LuCI 按**位置**把实参绑到
	 * params 的名字上，rpcd/ucode 再按名字取值，中间任何一处错位都会让
	 * 参数落到相邻字段。改顺序时请三处一起改。
	 */
	/* `enable` 只属于 `power` / `set_ims`，`all` 只属于 `store_drop`：
	 * 其余动作传 undefined（LuCI 会把它从 JSON 里省略）。
	 * 这条不是洁癖 —— `false` 是**合法布尔**，会一路序列化到后端，
	 * 而 `power` 会真的动射频，不能让一个含义错位的 false 误触发关闭。 */
	var enable = (action === 'power' || action === 'set_ims')
		? (params.enable === true || params.enable === '1' || params.enable === 'true')
		: undefined;
	var all = (action === 'store_drop')
		? (params.all === true || params.all === '1' || params.all === 'true')
		: undefined;
	var req = rpcSms(
		action,                 // action
		params.destination,     // destination
		params.message,         // message
		params.smsc,            // smsc
		params.mem,             // mem
		params.indices,         // indices
		params.session_id,      // session_id
		params.ttl_ms,          // ttl_ms
		params.dedup_key,       // dedup_key
		enable,                 // enable
		params.number,          // number
		params.items,           // items
		all                     // all
	);
	return withTimeout(req, budget, '短信操作超时（模组可能正忙或正在重连，请稍后重试）')
		.then(function (resp) {
			resp = resp || {};
			if (resp.success === false) {
				if (resp.cause === 'modem-offline') {
					self.noteModemOffline(resp.error);
					return { success: false, error: resp.error || self.modemOfflineText(), cause: 'modem-offline' };
				}
				if (resp.cause === 'circuit-open') {
					self.markBackendDown('circuit-open', resp.error);
				}
				/* 短信优先模式占用：2s 退避自动重试一次（issue #23），不计熔断 */
				if (!retried && typeof resp.error === 'string' && resp.error.indexOf('sms_busy:') === 0) {
					return new Promise(function (resolve) {
						setTimeout(function () {
							resolve(self.sms(action, params, true));
						}, 2000);
					});
				}
				self.noteCommandFailure(resp.cause);
				return { success: false, error: resp.error || '短信操作失败', cause: resp.cause };
			}
			self.noteModemOnline();
			self.noteCommandSuccess();
			self.markBackendUp();
			return { success: true, result: resp };
		})
		.catch(function (err) {
			self.noteCommandFailure('timeout');
			return { success: false, error: (err && err.message) || '短信操作失败', cause: 'timeout' };
		});
};

/*
 * 熔断器状态更新。
 *   - 'not-listening' / 'not-connected' / 'circuit-open' 视为
 *     「后端或链路整体不可用」，直接开闸（这些错误重试必然还是失败）。
 *   - 其它失败（含超时、模组返回 ERROR）累计到 3 次才开闸。
 * 开闸时长固定 8s：够后端完成一轮重连退避，又不会让用户等太久。
 *
 * 关键：开闸的同时把 state 置为 'degraded'，让所有页面立刻：
 *   a) 停止继续发请求（sendCommand 开头就会拦下）；
 *   b) 弹出「后端未就绪」提示条。
 * 这一步不能只依赖 healthCheck —— 探活在并发场景下可能还没返回，
 * 而数据请求已经先失败了；让熔断与探活两条路径都能驱动降级，
 * 才能保证「后端异常时页面一定给出提示」。
 */
ATClient.prototype.noteCommandFailure = function (cause) {
	/* 模组未连接不是通道/后端故障，由 noteModemOffline 单独节流，不计入熔断 */
	if (cause === 'modem-offline') return;
	if (cause === 'not-listening' || cause === 'not-connected' || cause === 'circuit-open') {
		this.failStreak = this.failThreshold;
	} else {
		this.failStreak = (this.failStreak || 0) + 1;
	}
	if (this.failStreak >= this.failThreshold) {
		this.circuitOpenUntil = Date.now() + this.circuitCooldownMs;
		if (this.state !== 'degraded') {
			this.connected = false;
			this.stopPolling();
			this.setConnectionState('degraded',
				this.backendDownError || 'AT 通道连续失败，后端可能未运行或已卡住');
			this.scheduleReconnect();
		}
	}
};

ATClient.prototype.noteCommandSuccess = function () {
	this.failStreak = 0;
	this.circuitOpenUntil = 0;
};

/* ---------- 订阅 ---------- */

ATClient.prototype.subscribe = function (cb) {
	if (this.subscribers.indexOf(cb) < 0) {
		this.subscribers.push(cb);
		if (this.connected) this.startPolling();
	}
};

ATClient.prototype.unsubscribe = function (cb) {
	var i = this.subscribers.indexOf(cb);
	if (i >= 0) this.subscribers.splice(i, 1);
	if (!this.subscribers.length) this.stopPolling();
};

ATClient.prototype.emitPush = function (resp) {
	for (var i = 0; i < this.subscribers.length; i++) {
		try { this.subscribers[i](resp); } catch (e) { console.error(e); }
	}
};

ATClient.prototype.onConnectionStateChange = function (cb) {
	this.stateCallbacks.push(cb);
	cb(this.state, this.error);
};

/*
 * 注销连接状态回调。
 *
 * 这个数组只增不减会带来真实的泄漏：ATClient 是**全页面单例**，
 * 而 ui.js 每次 Ui.startup() 都会注册一个闭包（捕获本页的 body 与 onReady），
 * SPA 内每切一次页面就多一个。旧回调虽然只是往已经脱离文档的 body 里插提示条、
 * 用户看不见，但它把整页 DOM 和页面数据一直吊在内存里，切得越多留得越多；
 * 每次状态变化还要把这些死页面的回调全部跑一遍。
 * 因此页面离场（Ui.onLeave）时按同一函数引用注销。
 */
ATClient.prototype.offConnectionStateChange = function (cb) {
	var i = this.stateCallbacks.indexOf(cb);
	if (i >= 0) this.stateCallbacks.splice(i, 1);
};

ATClient.prototype.dispatchRawData = function (text, atMs) {
	var self = this;
	/* atMs 是后端 nettime 给的权威上报时刻，透传给解析层给 URC 打业务时间。 */
	var parsed = parseRawData(text, atMs);
	for (var i = 0; i < parsed.length; i++) {
		self.emitPush({ success: true, type: 'urc_data', data: parsed[i] });
	}
};

/* ================= UCI 保存/应用编排 =================
 *
 * 背景：直接在页面里连续调用 set → save → apply
 * 这条链路存在三个与 OpenWrt 标准「保存及应用」流程不一致的地方：
 *
 *   1) 缺少「未保存更改的确认」。OpenWrt 的 CBI 表单在离开页面时会提示
 *      「有未保存的更改」，本应用的自定义 E() 表单没有挂到该机制上，
 *      用户改完不点保存直接切页，改动静默丢失，表现为「保存了但没生效」。
 *
 *   2) set/save/apply 三段各自独立，任何一段失败都只是整体 reject，
 *      无法区分「写内存失败」「落盘失败」「reload 失败」，用户看到的是
 *      一句笼统的「保存失败」。
 *
 *   3) reload 触发依赖 apply() 内部生成的配置 hash。当 mt5700d 的
 *      UCI 变更 hash 与上一次相同（例如只改了 service.js 里不写盘的派生
 *      项），rpcd 的 apply 会因为「无待应用变更」直接返回 ubus 状态码 5
 *      (NO_DATA)，前端把它当成失败——实际上配置已经生效。
 *
 * 本模块把上述流程收敛为一处，对外只暴露 uciSave(section) 与
 * uciHasChanges(section)，语义与 LuCI 的「保存并应用」按钮一致。
 */
var AtUci = {
	// 当前页面是否有未保存更改（true=有）
	_dirty: false,
	_beforeUnload: null,

	// 查询脏标记（抽屉打开时记录基线，放弃关闭时据此决定是否清除）
	isDirty: function () {
		return this._dirty;
	},

	// 标记当前页面存在未保存更改，并在离开时提示（等价 LuCI 自带行为）
	markDirty: function () {
		if (this._dirty) return;
		this._dirty = true;
		this._beforeUnload = function (ev) {
			if (!AtUci._dirty) return undefined;
			ev.preventDefault();
			ev.returnValue = '';
			return '';
		};
		window.addEventListener('beforeunload', this._beforeUnload);
	},

	// 清除未保存标记（保存/应用成功、或用户主动放弃时调用）
	clearDirty: function () {
		this._dirty = false;
		if (this._beforeUnload) {
			window.removeEventListener('beforeunload', this._beforeUnload);
			this._beforeUnload = null;
		}
	},

	// 查询 rpcd 侧是否存在待应用变更（诊断用）。
	//
	// 注意：L.uci.changes 在 luci.js 26.x 里没有声明 params，传进去的参数只会被当成
	// 「私有参数」丢掉，ubus 收到的是空 params → rpcd 返回的是**按配置分组的大表**
	// （{mt5700d: [...], ...}），不是扁平数组。所以这里必须兼容两种形态，且绝不能
	// 用它的结果决定「要不要保存」——表单改动先落在浏览器状态里，只有 uci.save()
	// 才写进 delta；按 delta 判空会在刚打开页面时把用户的改动静默跳过。
	uciHasChanges: function (section) {
		return L.uci.changes().then(function (changes) {
			if (Array.isArray(changes))
				return changes.length > 0;
			if (changes && typeof changes === 'object') {
				var mine = changes[section];
				if (Array.isArray(mine))
					return mine.length > 0;
				return Object.keys(changes).length > 0;
			}
			return !!changes;
		}).catch(function () {
			return true;
		});
	},

	/**
	 * 保存并应用（等价 CBI 底部「保存并应用」按钮）。
	 * 返回 { applied: bool, saved: bool, appliedSkipped: bool }
	 */
	uciSave: function (section, opts) {
		var self = this;
		var result = { saved: false, applied: false, appliedSkipped: false, changes: null };

		// 始终 save → apply：save 只把浏览器暂存的改动下发给 rpcd（uci/set），
		// apply 才做 commit + 触发 procd reload。不做「有没有变更」的前置判断，
		// 否则页面刚打开、rpcd delta 为空时会把用户这一轮的编辑直接跳过。
		return L.uci.save(section).then(function () {
			result.saved = true;
			return L.uci.apply(10);
		}).then(function () {
			result.applied = true;
			return result;
		}, function (err) {
			return self.recoverNoData(err, result);
		}).catch(function (err) {
			// 把阶段性结果附在错误上：调用方（配置抽屉）据此区分
			// 「save 已落盘但 apply 失败」与「尚未落盘」，放弃修改时
			// 前者需要把回滚后的原值重新 save 到磁盘，不能只回滚内存暂存。
			if (err && typeof err === 'object') err.uciSaveResult = result;
			throw err;
		});
	},

	/**
	 * 兜住 rpcd `uci/apply` 的 UBUS_STATUS_NO_DATA(5)。
	 *
	 * 语义：rpcd 的 rpc_uci_apply_access() 遍历会话 delta，只统计**非空**配置
	 * 文件；一个都没有就直接返回 5（rpcd uci.c）。delta 为空 = 磁盘已是最新，
	 * 这一轮确实没有需要提交的差异，保存是成功的。
	 *
	 * 为什么可以判定为成功而不是吞错：L.uci.save() 里每条 uci/set 都是
	 * reject:true，任何一条没写进 delta 都会先 reject，根本走不到 apply；
	 * 能走到 apply 说明 set 阶段全成功。
	 *
	 * 为什么按文案兜底：LuCI 的 RPCError **不带 code 字段**，ubus 码只在
	 *   `RPC call to uci/apply failed with ubus code 5: 无已接收数据`
	 * 这段文字里；且文案随语言/版本变化（未收到数据 / 无已接收数据 / No data），
	 * 旧实现只匹配「未收到数据」，在 26.x 上必然漏判（本次实机即此）。
	 */
	recoverNoData: function (err, result) {
		// apply 的正常返回是 0（空 reply → rpc 层折成 0）；confirm 轮询失败时
		// LuCI 直接 reject 数字，这里一并按码处理。
		var code = (typeof err === 'number') ? err : (err && err.code);
		var msg = (err && (err.message || err.msg)) || String(err == null ? '' : err);
		var noData = code === 5 ||
			/no[ _-]?data|未收到数据|无已接收数据/i.test(msg);
		if (!noData) throw err;
		result.applied = true;
		result.appliedSkipped = true;
		return result;
	}
};

/* ================= 解析工具 ================= */

function extractATData(data, command) {
	var m = data.match(new RegExp(command.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ':\\s*([^\\r\\n]+)'));
	return m ? m[1] : null;
}

function extractATDataMultiline(data, command) {
	var re = new RegExp(command.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ':\\s*(.+)');
	return data.split('\n')
		.map(function (line) { var m = line.match(re); return m ? m[1].trim() : null; })
		.filter(Boolean);
}

function convertRsrp(raw) { return raw === 0 ? -140 : (raw >= 97 ? -44 : -140 + raw); }
function convertRsrq(raw) { return raw === 0 ? -19.5 : (raw >= 34 ? -3 : -19.5 + raw * 0.5); }
function convertSinr(raw) {
	var v = raw === 0 ? -20 : (raw >= 251 ? 30 : -20 + raw * 0.2);
	v = Math.min(30, Math.max(-20, v));
	/* 0.2 dB 步进的二进制浮点误差会拼出 25.200000000000003 这类显示，统一保留 1 位小数 */
	return Math.round(v * 10) / 10;
}
function convertRssi(raw) { return raw === 0 ? -120 : (raw >= 96 ? -25 : -121 + raw); }
/* WCDMA 的 RSCP 与 RSSI 同量程（-120…-25 dBm，96 表示 -25 dBm 及以上） */
/* WCDMA 的 Ec/Io：0 → < -32 dB，步进 0.5 dB，65 → 0 dB 及以上 */
function convertEcio(raw) { return raw === 0 ? -32 : (raw >= 65 ? 0 : -32 + raw * 0.5); }

function calculateSignalPercent(rsrp) {
	if (!rsrp || rsrp >= 0) return '';
	var ratio = (rsrp - (-110)) / ((-70) - (-110));
	return Math.round(Math.max(0, Math.min(1, ratio)) * 100) + '%';
}

function hexToIP(hex) {
	if (!hex || typeof hex !== 'string') return '0.0.0.0';
	var clean = hex.trim().replace(/[\r\n]/g, '');
	if (!/^[0-9A-Fa-f]+$/.test(clean)) return '0.0.0.0';
	if (clean.length !== 8) clean = clean.padStart(8, '0').substring(0, 8);
	var bytes = [];
	for (var i = 0; i < 8; i += 2) bytes.push(parseInt(clean.substring(i, i + 2), 16) || 0);
	while (bytes.length < 4) bytes.push(0);
	return bytes.reverse().join('.');
}

/*
 * 温度换算的唯一实现在 parse.js（Parse.parseTemperature，手册 17.1.3：
 * 单位 0.1℃、65535 为查询失败归 null）。此处只做转接，避免两处判定走偏；
 * 用函数包一层而非直接取 Parse.parseTemperature，是为了不在模块加载期
 * 依赖 parse.js 的求值顺序。
 */
function parseTemperature(v) {
	return Parse.parseTemperature(v);
}

/* 字节数人话化（使用量/速率/归档占用共用；负数与非数值一律按 0 处理） */
function formatFlow(bytes) {
	var b = Number(bytes);
	if (!isFinite(b) || b < 0) b = 0;
	if (b >= 1099511627776) return (b / 1099511627776).toFixed(2) + ' TB';
	if (b >= 1073741824) return (b / 1073741824).toFixed(2) + ' GB';
	if (b >= 1048576) return (b / 1048576).toFixed(2) + ' MB';
	if (b >= 1024) return (b / 1024).toFixed(2) + ' KB';
	return Math.round(b) + ' B';
}

function formatDuration(seconds, showDays) {
	if (showDays) {
		var d = Math.floor(seconds / 86400);
		var h = Math.floor((seconds % 86400) / 3600);
		var m = Math.floor((seconds % 3600) / 60);
		return d + '天' + h + '时' + m + '分' + (seconds % 60) + '秒';
	}
	var h2 = Math.floor(seconds / 3600);
	var m2 = Math.floor((seconds % 3600) / 60);
	return h2 + '时' + m2 + '分' + (seconds % 60) + '秒';
}

/*
 * 把后端给的毫秒时刻（nettime::now_ms，NTP 优先）格式化为本地时区时刻串。
 *
 * 关键：入参必须来自后端 epoch，不能用 `serverClock(Date.now())` —— 那等于
 * 绕回浏览器时钟，正是本函数要消灭的用法。`new Date(ms)` 在这里只对**已确定的
 * 时刻**做格式化（与 logs.js 的 epoch 展示同一口径），不读取"现在几点"。
 * 后端没给（老固件 / 应答缺字段）时返回 null，调用方据此显示"时间未知"，
 * 而不是拿浏览器时钟冒充。
 */
function serverClock(atMs, withDate) {
	if (atMs == null || !isFinite(atMs)) return null;
	var d = new Date(Number(atMs));
	if (isNaN(d.getTime())) return null;
	function p2(n) { return (n < 10 ? '0' : '') + n; }
	var hm = p2(d.getHours()) + ':' + p2(d.getMinutes()) + ':' + p2(d.getSeconds());
	if (!withDate) return hm;
	return d.getFullYear() + '-' + p2(d.getMonth() + 1) + '-' + p2(d.getDate()) + ' ' + hm;
}

var NR_BANDS = {
	'1': '2100 MHz (FDD)', '2': '1900 MHz (FDD)', '3': '1800 MHz (FDD)', '5': '850 MHz (FDD)',
	'7': '2600 MHz (FDD)', '8': '900 MHz (FDD)', '20': '800 MHz (FDD)', '28': '700 MHz (FDD)',
	'38': '2600 MHz (TDD)', '40': '2300 MHz (TDD)', '41': '2500 MHz (TDD)', '77': '3700 MHz (TDD)',
	'78': '3500 MHz (TDD)', '79': '4700 MHz (TDD)'
};
var LTE_BANDS = {
	'1': '2100 MHz', '2': '1900 MHz', '3': '1800 MHz', '4': '1700 MHz (AWS)', '5': '850 MHz',
	'7': '2600 MHz', '8': '900 MHz', '12': '700 MHz', '20': '800 MHz', '28': '700 MHz', '38': '2600 MHz',
	'39': '1900 MHz', '40': '2300 MHz', '41': '2500 MHz', '42': '3400 MHz', '43': '3700 MHz'
};
function bandName(kind, band) {
	var table = kind === 'NR' ? NR_BANDS : LTE_BANDS;
	return table[String(band)] || ('Band ' + band);
}

/* ---- ^HCSQ / 信号 ---- */

/*
 * 手册 13.5「AT^HCSQ - 查询上报信号强度」的权威字段表（第 323 页）：
 *
 *   <sysmode>   value1       value2       value3       value4    value5
 *   "GSM"       gsm_rssi     -            -            -         -
 *   "WCDMA"     wcdma_rssi   wcdma_rscp   wcdma_ecio   -         -
 *   "LTE"       lte_rssi     lte_rsrp     lte_sinr     lte_rsrq  -
 *   "NR"        5g_rsrp      5g_sinr      5g_rsrq      -         -
 *   "NOSERVICE" -            -            -            -         -
 *
 * 两个制式既不同字段数也不同顺序，绝不能共用同一套下标：
 *   - NR 没有 RSSI，第一个数值就是 RSRP，SINR 在 value2、RSRQ 在 value3；
 *   - LTE 前面多一个 RSSI，SINR 在 value3、RSRQ 在 value4（与 NR 相反）。
 *
 * 注意：若把 LTE 当成 <rsrp>,<rsrq>,<sinr> 解析，4G 下 RSRQ 与 SINR 会整体
 * 错位：^HCSQ: "LTE",45,34,106,19 会被解成 RSRP=-106 / RSRQ=-3 / SINR=-16.2，
 * 而按手册应为 RSSI=-76 / RSRP=-106 / SINR=1.2 / RSRQ=-10 —— 真正的 SINR
 * （106 → 1.2 dB）被当成 RSRQ 吃掉，界面上表现为「4G 下 SINR 读不出来」。
 */
function parseHCSQ(data) {
	var str = extractATData(data, '^HCSQ');
	if (!str) return null;
	var p = str.split(',');
	var mode = p[0] ? p[0].replace(/"/g, '').trim() : '';
	var networkMode;
	if (mode.indexOf('NR') === 0) networkMode = 'NR';
	else if (mode.indexOf('LTE') === 0) networkMode = 'LTE';
	else if (mode.indexOf('WCDMA') === 0) networkMode = 'WCDMA';
	else if (mode.indexOf('GSM') === 0) networkMode = 'GSM';
	else networkMode = mode || '';
	var result = { networkMode: networkMode, rssi: null, rscp: null, ecio: null, rsrp: null, rsrq: null, sinr: null };
	/*
	 * 取第 i 个数值字段并换算。255（手册：未知或不可测）与非数字一律按「无数据」
	 * 返回 null，避免把无效值换算成 -44 dBm / -3 dB 这类看着正常、实为假的数据。
	 */
	function pick(i, conv) {
		if (i >= p.length) return null;
		var v = parseInt(p[i], 10);
		if (isNaN(v) || v === 255) return null;
		return conv(v);
	}
	if (networkMode === 'NR') {
		/* "NR",<5g_rsrp>,<5g_sinr>,<5g_rsrq>（兼容 3 或 4 个数值字段） */
		result.rsrp = pick(1, convertRsrp);
		result.sinr = pick(2, convertSinr);
		result.rsrq = pick(3, convertRsrq);
	} else if (networkMode === 'LTE') {
		/* "LTE",<lte_rssi>,<lte_rsrp>,<lte_sinr>,<lte_rsrq> */
		result.rssi = pick(1, convertRssi);
		result.rsrp = pick(2, convertRsrp);
		result.sinr = pick(3, convertSinr);
		result.rsrq = pick(4, convertRsrq);
	} else if (networkMode === 'WCDMA') {
		/* "WCDMA",<wcdma_rssi>,<wcdma_rscp>,<wcdma_ecio> */
		result.rssi = pick(1, convertRssi);
		result.rscp = pick(2, convertRssi);
		result.ecio = pick(3, convertEcio);
	} else {
		/* "GSM",<gsm_rssi>，以及未知 / 纯数字制式的兜底 */
		result.rssi = pick(1, convertRssi);
	}
	return result;
}

/* ---- PS 注册状态 ---- */

function psRegText(stat) {
	switch (parseInt(stat, 10)) {
		case 0: return '未注册，正在搜索';
		case 1: return '已注册（本地网络）';
		case 2: return '未注册，正在搜索（但允许紧急呼叫）';
		case 3: return '注册被拒绝';
		case 4: return '未知';
		case 5: return '已注册（漫游）';
		default: return '等待状态中';
	}
}

/* ---- raw_data 拆分（^PDCPDATAINFO / URC） ---- */

function parseRawData(text, atMs) {
	var out = [];
	var re = /\^PDCPDATAINFO:\s*([^\r\n]+)/g;
	var m, rest = text;
	while ((m = re.exec(text)) !== null) {
		var fields = m[1].split(',');
		out.push({ type: 'PDCP', raw: m[1], parsed: parsePDCP(fields) });
		rest = rest.replace(m[0], '');
	}
	// 其余 URC
	var lines = rest.split('\n');
	for (var i = 0; i < lines.length; i++) {
		var line = lines[i].trim();
		if (!line) continue;
		if (line.indexOf('^HCSQ:') === 0) {
			out.push({ type: 'HCSQ', raw: line, parsed: parseHCSQ(line) });
		} else if (line.indexOf('^CERSSI:') === 0) {
			out.push({ type: 'CERSSI', raw: line });
		} else if (line.indexOf('^REJINFO') === 0) {
			// 网络拒绝原因主动上报；atMs 是后端 nettime 给的权威上报时刻
			out.push({ type: 'REJINFO', raw: line, parsed: Parse.parseRejInfo(line, atMs) });
		}
	}
	return out;
}

/* ---- PDCP 14 字段 ---- */

function parsePDCP(fields) {
	var obj = {};
	obj.rx_bytes = parseInt(fields[0], 10) || 0;
	obj.tx_bytes = parseInt(fields[1], 10) || 0;
	obj.rx_pkts = parseInt(fields[2], 10) || 0;
	obj.tx_pkts = parseInt(fields[3], 10) || 0;
	obj.rx_rate = parseInt(fields[4], 10) || 0;
	obj.tx_rate = parseInt(fields[5], 10) || 0;
	obj.rx_pdcp_delay = parseInt(fields[6], 10) || 0;
	obj.tx_pdcp_delay = parseInt(fields[7], 10) || 0;
	obj.rx_pkt_loss = parseInt(fields[8], 10) || 0;
	obj.tx_pkt_loss = parseInt(fields[9], 10) || 0;
	obj.rx_retx_pct = parseInt(fields[10], 10) || 0;
	obj.tx_retx_pct = parseInt(fields[11], 10) || 0;
	obj.rx_volte_bytes = parseInt(fields[12], 10) || 0;
	obj.tx_volte_bytes = parseInt(fields[13], 10) || 0;
	obj.downSpeed = obj.rx_rate / 1024;   // Kbps（原始速率）
	obj.upSpeed = obj.tx_rate / 1024;
	return obj;
}

/* ---- MONSC ---- */

/*
 * 3GPP 规定的 PCI 取值上限，用于判断十六进制解析是否越界。
 *   NR  : TS 38.211，N_ID^cell 共 1008 个 → 0~1007 (0x3EF)
 *   LTE : TS 36.211，共 504 个          → 0~503
 * （WCDMA 的 PSC 手册 13.9.3 明确是十进制 0~511，不走十六进制解析，故不在此列）
 */
var PCI_MAX_NR = 1007;
var PCI_MAX_LTE = 503;

/*
 * 手册 13.9.3 给出的 NR 三个测量字段的「无效值」哨兵（模组没测到时就填这三个数）：
 *   RSRP 无效 -1256（= -157 × 8）、RSRQ 无效 -348（= -43.5 × 8）、SINR 无效 -188。
 * 它们会越出各自的合法区间（RSRP -156~-31、RSRQ -43~20、SINR -23~40），
 * 当成真实读数显示会报出 -1256 dBm 这种荒谬值，故一律归一成 null。
 */
var NR_RSRP_INVALID = -1256;
var NR_RSRQ_INVALID = -348;
var NR_SINR_INVALID = -188;

/* 手册 13.9.3 的 <SCS> 编码：0~4 → 15/30/60/120/240 kHz */
var NR_SCS_KHZ = [15, 30, 60, 120, 240];

/*
 * PCI 十六进制解析（带越界回退）。
 *
 * 背景：^MONSC 的 NR 分支 PCI 明确为十六进制（手册 13.9.3，取值 0~0x3EF，
 * 实测 0x80 → 128），LTE 分支实测同样为十六进制。但模组在部分制式/固件上
 * 会以十进制上报 PCI，此时把 "500" 按 16 进制解析会得到 1280，
 * 已越出该制式的取值上限，属于明显错误。
 *
 * 策略（向后兼容）：先按十六进制解析；仅当结果越出该制式上限、
 * 而十进制解释落在合法区间时，才回退为十进制。
 * 十六进制上报的既有行为因此完全不变，十进制上报也不再被放大成越界值。
 */
function parsePciHex(raw, maxAllowed) {
	if (raw === undefined || raw === null) return 0;
	var txt = String(raw).trim().replace(/^0[xX]/, '');
	if (txt === '') return 0;
	var hex = parseInt(txt, 16);
	var dec = parseInt(txt, 10);
	if (!isFinite(hex)) return isFinite(dec) ? dec : 0;
	if (!isFinite(dec)) return hex;
	if (hex > maxAllowed && dec <= maxAllowed) return dec;
	return hex;
}

/*
 * PCI 十进制解析。用于无前导制式的旧编码格式 B：
 * 该格式的 rsrp/rsrq/sinr 都是需要 convert* 还原的十进制编码值，
 * PCI 与其同源，也应按十进制读取（PR #16 之前的实现即如此）。
 */
function parsePciDec(raw) {
	if (raw === undefined || raw === null) return 0;
	var txt = String(raw).trim();
	if (txt === '') return 0;
	var dec = parseInt(txt, 10);
	return isFinite(dec) ? dec : 0;
}

/*
 * ^MONSC 测量值取值：手册 13.9.3 说明「暂时未获取到的参数留空」，NR 另有
 * 无效值哨兵。留空与哨兵都不是真实读数，统一归一为 null，由上层决定回落
 * （例如 4G 的 SINR 一律改由 ^HCSQ 补齐）。
 */
function monscMeasure(raw, invalid) {
	if (raw === undefined || raw === null || raw === '') return null;
	var v = parseFloat(raw);
	if (!isFinite(v)) return null;
	if (invalid !== undefined && v === invalid) return null;
	return v;
}

function parseMONSC(data) {
	var str = extractATData(data, '^MONSC');
	if (!str) return null;
	var p = str.split(',').map(function (s) { return s.trim(); });
	/*
	 * 手册 13.9.1 的应答恒为 `^MONSC: <RAT>[,<cell_paras>]`，<RAT> ∈
	 * WCDMA / LTE / NR / NONE（NONE = 无服务，其后不带小区参数）。
	 * 三种制式的 <cell_paras> 顺序互不相同，必须分支取值（13.9.3 参数表 +
	 * 13.9.5 例句）：
	 *   LTE  ^MONSC: LTE,460,01,1650,A54933,1F3,183D,-98,-5,-72
	 *        <MCC>,<MNC>,<ARFCN 十进制 0~133121>,<Cell_ID hex>,<PCI hex 0~0x1F7>,
	 *        <TAC hex>,<RSRP -140~-44>,<RSRQ -19.5~-3>,<RSSI -90~-25>
	 *   NR   ^MONSC: NR,460,01,1650,1,AB12345678,1F3,1234AB,-80,-10,32
	 *        <MCC>,<MNC>,<ARFCN-NR 0~2279166>,<SCS 0~4>,<Cell_ID hex>,
	 *        <PCI hex 0~0x3EF>,<TAC hex>,<RSRP>,<RSRQ>,<SINR>
	 *   WCDMA
	 *        <MCC>,<MNC>,<ARFCN 0~16383>,<PSC 0~511>,<Cell_ID hex>,<LAC hex>,
	 *        <RSCP>,<RXLEV>,<EC/N0>,<DRX>,<URA>
	 * 下标必须与 Rust 侧 urc.rs::query_monsc 保持一致，否则页面显示的小区参数
	 * 与后台主动推送的会互相矛盾。RSRP/RSRQ/SINR 为直接工程值（dBm/dB/dB），
	 * 不需要 convert* 还原。
	 *
	 * 历史坑（本次修正）：LTE 分支曾按「TAC,CID,PCI,ARFCN」取值，把 p[3] 当 TAC、
	 * p[6] 当 ARFCN —— 手册与例句都表明 p[3] 是**十进制 ARFCN**、p[6] 是
	 * **十六进制 TAC**（41134 / 1650 这类频点不可能是 TAC，8103 / 183D 这类
	 * 十六进制不可能是 ARFCN）。错位会让 getBandFromLteArfcn 拿 TAC 去推频段，
	 * 4G 下显示的频段/频点全是错的。
	 */
	var hasLeadingMode = p.length > 0 && !/^-?\d+$/.test(p[0]);
	var d;
	if (hasLeadingMode) {
		var rat = (p[0] || '').replace(/"/g, '').trim().toUpperCase();
		/* 手册 13.9.3：NONE 表示无网络，其后不带小区参数，按「读不到」处理 */
		if (rat === 'NONE') return null;
		if (rat === 'LTE') {
			d = {
				sysMode: 'LTE',
				mcc: p[1] || '',
				mnc: p[2] || '',
				/* <ARFCN> 十进制频点：频段由此反推（getBandFromLteArfcn） */
				channel: p[3] || '',
				cid: p[4] || '',
				pci: parsePciHex(p[5], PCI_MAX_LTE),
				/* <TAC> 十六进制跟踪区域码 */
				lac: p[6] || '',
				rsrp: monscMeasure(p[7]),
				rsrq: monscMeasure(p[8]),
				/* LTE 布局里没有 SINR 字段，末位是 RSSI；4G 的 SINR 由 ^HCSQ 兜底 */
				sinr: null,
				rssi: monscMeasure(p[9])
			};
		} else if (rat === 'NR') {
			var scsCode = parseInt(p[4], 10);
			d = {
				sysMode: 'NR',
				mcc: p[1] || '',
				mnc: p[2] || '',
				/* <ARFCN-NR>：手册 13.9.2 明确这是 SSB 频点，与上下行频点可以不一致 */
				channel: p[3] || '',
				/* <SCS> 子载波间隔编码 0~4（旧注释把它误称为「flag 位」） */
				scs: isFinite(scsCode) ? scsCode : null,
				scsKHz: NR_SCS_KHZ[scsCode] !== undefined ? NR_SCS_KHZ[scsCode] : null,
				cid: p[5] || '',
				pci: parsePciHex(p[6], PCI_MAX_NR),
				lac: p[7] || '',
				rsrp: monscMeasure(p[8], NR_RSRP_INVALID),
				rsrq: monscMeasure(p[9], NR_RSRQ_INVALID),
				sinr: monscMeasure(p[10], NR_SINR_INVALID)
			};
		} else {
			/* WCDMA：PCI 位置其实是 PSC（十进制 0~511），信号量为 RSCP/RXLEV/EC-N0 */
			d = {
				sysMode: rat,
				mcc: p[1] || '',
				mnc: p[2] || '',
				channel: p[3] || '',
				pci: parsePciDec(p[4]),
				cid: p[5] || '',
				lac: p[6] || '',
				rsrp: monscMeasure(p[7]),
				rssi: monscMeasure(p[8]),
				rsrq: monscMeasure(p[9]),
				sinr: null
			};
		}
	} else {
		/*
		 * 无前导 <RAT> 的旧固件编码格式：手册 13.9.1 不认这种布局，仅作为
		 * 早期固件的兼容兜底保留（现网 MT5700M-CN 一律带 <RAT> 前缀）。
		 * 该格式的 rsrp/rsrq/sinr 是需要 convert* 还原的编码值，与上面的
		 * 直接工程值不同，不要与本手册布局混用。
		 */
		d = {
			mcc: p[0] || '',
			mnc: p[1] || '',
			lac: p[2] || '',
			cid: p[3] || '',
			/* 旧编码格式的制式在末位字段，据此选择 PCI 上限 */
			pci: (p[9] || '').replace(/"/g, '').trim().toUpperCase() === 'NR'
				? parsePciHex(p[4], PCI_MAX_NR)
				: parsePciDec(p[4]),
			channel: p[5] ? p[5].trim() : '',
			rsrp: p[6] !== undefined ? convertRsrp(parseInt(p[6], 10)) : null,
			rsrq: p[7] !== undefined ? convertRsrq(parseInt(p[7], 10)) : null,
			sinr: p[8] !== undefined ? convertSinr(parseInt(p[8], 10)) : null,
			sysMode: p[9] ? p[9].replace(/"/g, '').trim() : ''
		};
	}
	d.signalPercent = calculateSignalPercent(d.rsrp);
	return d;
}

/* ---- HFREQINFO 载波 ---- */

/*
 * ^HFREQINFO:<n>,<sysmode>,<band>,<dl_fcn>,<dl_freq>,<dl_bw>,
 *            <ul_fcn>,<ul_freq>,<ul_bw>,   （每组 7 字段）
 *            <band>,<dl_fcn>,<dl_freq>,<dl_bw>,
 *            <ul_fcn>,<ul_freq>,<ul_bw>    （可有多组）
 *
 * 布局：共享头 2 字段（n, sysmode）+ N × 7 字段载波组。
 * NR 最多 4 组。同一行可上报多组载波（如 SA n78+n78 CA 场景），
 * 旧版每行只解析第一组（p[2..8]），第二组及之后被丢弃，页面误显示单载波。
 *
 * 手册 13.16.3 权威字段顺序（实测 NR n41 单组）：
 *   0,7,41,513000,2565000,100000,513000,2565000,100000
 *   -> n=0  sysmode=7(NR)  band=41  dl_fcn=513000
 *      dl_freq=2565000kHz(2565MHz)  dl_bw=100000kHz(100MHz)
 *      ul_fcn=513000  ul_freq=2565000kHz  ul_bw=100000kHz
 *
 * 实测 SA 同行多组（n78+n78，2+7×2=16 字段）：
 *   0,7,78,636664,3549960,100000,636664,3549960,100000,
 *    78,630000,3450000,100000,0,0,1400
 *   -> 第一组 n78 dl=636664/3549.96MHz/100MHz ul=636664/3549.96MHz/100MHz
 *   -> 第二组 n78 dl=630000/3450MHz/100MHz ul=0/0/1400kHz（上行占位，非有效双上行）
 *
 * 注意：本命令只上报频率/带宽，不返回 RSRP/RSRQ/SINR。信号质量一律取自
 * ^MONSC / ^MONSSC（13.9.3 / 13.27），不要在此处解析信号字段。
 *
 * 兼容性：行长度必须满足 (len-2) % 7 === 0（单组 len=9、两组 len=16…）；
 * 不完整行跳过，避免 parseInt 截断非法字段产生残缺载波。
 * 保留原始共享 n，不人为改为载波索引。
 */
function parseHFREQINFO(data) {
	var out = [];
	var lines = extractATDataMultiline(data, '^HFREQINFO');
	for (var i = 0; i < lines.length; i++) {
		var p = lines[i].split(',').map(function (s) { return s.trim(); });
		if (!p.length) continue;
		var syscode = p[1] ? p[1].replace(/"/g, '').trim() : '';
		var sysMode = sysModeName(syscode);
		var sharedN = p[0] !== undefined ? parseInt(p[0], 10) : 0;
		/* 共享头 2 字段后，每 7 字段一组；行长度不完整则跳过 */
		if (p.length < 9 || (p.length - 2) % 7 !== 0) continue;
		for (var off = 2; off < p.length; off += 7) {
			var g = p.slice(off, off + 7);
			out.push({
				n: sharedN,
				sysModeCode: syscode,
				sysMode: sysMode,
				band: g[0] ? g[0].trim() : '',
				dlFcn: g[1] ? g[1].trim() : '',
				dlFreqKHz: g[2] ? parseInt(g[2], 10) : 0,
				dlBwKHz: g[3] ? parseInt(g[3], 10) : 0,
				ulFcn: g[4] ? g[4].trim() : '',
				ulFreqKHz: g[5] ? parseInt(g[5], 10) : 0,
				ulBwKHz: g[6] ? parseInt(g[6], 10) : 0
			});
		}
	}
	return out;
}

/*
 * AT^NRSSBID? —— 查询小区 SSB 信息（手册 13.28，PDF 第 378~381 页）
 * --------------------------------------------------------------------------
 * 语法：^NRSSBID: <ARFCN-NR>,<CID>,<PCI>,<RSRP>,<SINR>,<TA>,
 *                <Scell_description>,<N_NB_CELL>[,<Ncell_description>]
 *
 * <Scell_description>（服务小区 SSB 信息 = Beam 测量结果）固定 8 组、16 个字段：
 *   <S_SSBID0>,<S_ID0_RSRP>, <S_SSBID1>,<S_ID1_RSRP>, ... <S_SSBID7>,<S_ID7_RSRP>
 *   · <S_SSBIDx>    无符号 8 位，服务区 SSB ID，范围 0~7，无效值 0xFF(255)
 *   · <S_IDx_RSRP>  有符号 16 位，该 SSB ID 对应 RSRP(dBm)，无效值 0x7FFF(32767)
 *
 * <Ncell_description>（邻区，每个 4 + 8 个字段，最多 N_NB_CELL=4 个）：
 *   <NB_PCI>,<NB_ARFCN>,<NB_RSRP>,<NB_SINR>,
 *   <NB_SSBID0>,<NB_ID0_RSRP>, ... 共 4 组（按 Beam 能量排序的前 4 个）
 *
 * 实测样例（内网测试机，SA 驻网）：
 *   ^NRSSBID: 504990,0000000c2840c002,128,-64,24,-1,
 *             1,-62,0,-63,2,-80,3,-81,4,-79,5,-78,6,-81,255,32767,
 *             1,643,504990,-66,24,7,-62,6,-75,5,-77,4,-78
 *   解读：服务小区 PCI=128 / RSRP=-64 / SINR=24；
 *         SSB 0~6 分别 -63/-62/-80/-81/-79/-78/-81 dBm，SSB 7 无效未上报；
 *         1 个邻区 PCI=643 / RSRP=-66 / SINR=24。
 *
 * 生效条件（手册原文，务必如实传达给 UI）：
 *   · SA  场景：仅在主模连接态、且网侧配置了测量时生效；
 *   · ENDC场景：仅在 ENDC 建立成功、且网侧配置了测量时生效；
 *   · 否则全部字段填无效值（SSB ID 0xFF / RSRP 0x7FFF），UI 必须显示「—」而不是 0。
 *
 * 无效值一律解析为 null，绝不转成 0 或 -140 之类的"看起来像真数"的占位值。
 */
var SSB_INVALID_ID = 0xFF;      /* 手册：SSB ID 无效值 0xFF */
var SSB_INVALID_RSRP = 0x7FFF;  /* 手册：RSRP/SINR 无效值 0x7FFF */

/* 单个数值：越界/无效/非数字一律返回 null。
 * 注意：0xFF 只是 **SSB ID**（8 位、0~7）的无效值；0x7FFF 只是
 * RSRP/SINR（有符号 16 位）的无效值。PCI/ARFCN 等无符号字段不得
 * 套用这两个哨兵（PCI=255 合法，ARFCN=32767 也合法），用 ssbUnsigned。 */
function ssbNum(raw, isUnsigned) {
	if (raw === undefined || raw === null || raw === '') return null;
	var v = parseInt(raw, 10);
	if (isNaN(v)) return null;
	if (isUnsigned) return v === SSB_INVALID_ID ? null : v;
	return v === SSB_INVALID_RSRP ? null : v;
}

/* 无符号普通字段（PCI / ARFCN / 邻区数）：手册未定义 0xFF 无效值，
 * 3GPP PCI 范围 0~1007、NR ARFCN 0~3279165，255 与 32767 都是真值，
 * 旧写法套 ssbNum(...,true) 会把它们误杀成 null（界面显示「—」）。 */
function ssbUnsigned(raw) {
	if (raw === undefined || raw === null || raw === '') return null;
	var v = parseInt(raw, 10);
	if (isNaN(v) || v < 0) return null;
	return v;
}

/*
 * 把「ID,RSRP」成对切片解析成按 SSB ID 0~7 索引的数组。
 * 上报顺序不保证按 ID 升序（实测就是 1,0,2,3,...），因此按 ID 归位；
 * 未出现的 ID 保留为 null（= 该波束本次未测量）。
 */
function ssbPairs(count, off, parts) {
	var byId = [];
	for (var i = 0; i < 8; i++) byId.push(null);
	for (var k = 0; k < count; k++) {
		var id = ssbNum(parts[off + k * 2], true);
		var rsrp = ssbNum(parts[off + k * 2 + 1], false);
		if (id === null || rsrp === null) continue;
		if (id < 0 || id > 7) continue;
		byId[id] = rsrp;
	}
	return byId;
}

function parseNRSSBID(data) {
	/* AT 回包为空 / 非字符串时不要抛错——轮询里失败是常态，返回 null 由 UI 显示「—」 */
	if (typeof data !== 'string' || !data) return null;
	var str = extractATData(data, '^NRSSBID');
	if (!str) return null;
	var parts = str.split(',').map(function (s) { return s.trim(); });
	/* 最小长度：6 个头字段 + 8 组服务小区（16 个）+ 1 个邻区计数 = 23 */
	if (parts.length < 23) return null;

	var scell = ssbPairs(8, 6, parts);
	var nbCount = ssbUnsigned(parts[22]) || 0;
	var neighbors = [];
	var base = 23;
	for (var n = 0; n < nbCount && base + 11 < parts.length + 1; n++) {
		var nb = {
			pci: ssbUnsigned(parts[base]),
			arfcn: ssbUnsigned(parts[base + 1]),
			rsrp: ssbNum(parts[base + 2], false),
			sinr: ssbNum(parts[base + 3], false),
			beams: ssbPairs(4, base + 4, parts)
		};
		neighbors.push(nb);
		base += 12;
	}

	return {
		arfcn: ssbUnsigned(parts[0]),
		cid: parts[1] || '',
		pci: ssbUnsigned(parts[2]),
		rsrp: ssbNum(parts[3], false),
		sinr: ssbNum(parts[4], false),
		ta: parts[5] !== undefined ? parseInt(parts[5], 10) : null,
		/* 服务小区 8 个波束的实测 RSRP(dBm)，下标 = SSB ID，未测量为 null */
		beams: scell,
		neighbors: neighbors
	};
}

/*
 * <sysmode> 制式编码（手册 13.16.3，^HFREQINFO 专用）：
 *   1 GSM（不支持）  3 WCDMA（不支持）  6 LTE  7 NR
 * 与 ^SYSINFOEX 的 <sysmode>（6=LTE、11=NR-5GC）不同，勿混用。
 */
function sysModeName(code) {
	if (code === '' || code == null) return '';
	var table = { '1': 'GSM', '3': 'WCDMA', '6': 'LTE', '7': 'NR' };
	var key = String(code).trim();
	return table[key] || String(code);
}

function operatorFromCode(code) {
	if (!code) return '未知运营商';
	var table = {
		'46000': '中国移动', '46001': '中国联通', '46002': '中国移动', '46003': '中国电信',
		'46004': '中国移动', '46005': '中国电信', '46006': '中国联通', '46007': '中国移动',
		'46008': '中国移动', '46009': '中国联通', '46011': '中国电信', '46013': '中国电信'
	};
	return table[code] || code;
}

/* ================= 导出 ================= */

// eslint-disable-next-line no-undef
var atClient = (function () {
	var instance = null;
	return function () {
		if (!instance) instance = new ATClient();
		return instance;
	};
})();

/*
 * 取承载 5G 流量的网络接口累计字节数。
 *
 * 与 PDCP 方案的本质区别：此路径完全不下发 AT 命令，只经 rpcd 读
 * /sys/class/net/<dev>/statistics/，因此不占用 AT 通道、不会影响模组工作。
 *
 * 返回 Promise<{success, device, rx_bytes, tx_bytes}>。
 * 速率（字节/秒）需由调用方按「两次采样差 ÷ 时间差」计算，
 * 因为单次计数是累计值，本身不含速率语义。
 */
function normalizeUsage(u) {
	if (!u) return null;
	return {
		total_rx: Number(u.total_rx) || 0,
		total_tx: Number(u.total_tx) || 0,
		start_ts: Number(u.start_ts) || 0,
		last_ts: Number(u.last_ts) || 0,
		now_ts: Number(u.now_ts) || 0,
		peak_rx: Number(u.peak_rx) || 0,
		peak_tx: Number(u.peak_tx) || 0,
		persist: Number(u.persist) ? 1 : 0,
		/* 自动清零：每月几号（1~31）。后端按自然月判定，大小月/闰年由 monthly 模块处理 */
		reset_day: Number(u.reset_day) || 0,
		/* 时刻来源（NTP / 设备时钟）：回退设备时钟时按日历清零可能不准，前端据此提示 */
		time_source: u.time_source || '',
		device: u.device || '',
		/* 统计来源：netdev=WAN 物理网卡 sysfs / modem=模组 AT^DSFLOWQRY */
		source: u.source === 'modem' ? 'modem' : 'netdev'
	};
}

function fetchNetRate(device) {
	return withTimeout(rpcNetRate(device || ''), 5000, '接口统计读取超时')
		.then(function (resp) {
			if (!resp || resp.success === false) {
				return { success: false, error: (resp && resp.error) || '读不到接口计数器' };
			}
			return {
				success: true,
				device: resp.device,
				rx_bytes: Number(resp.rx_bytes) || 0,
				tx_bytes: Number(resp.tx_bytes) || 0
			};
		})
		.catch(function (err) {
			return { success: false, error: (err && err.message) || '接口统计读取失败' };
		});
}

/*
 * 读取使用量快照（后端常驻统计，前端只读）。
 */
function fetchUsage() {
	return withTimeout(rpcUsage(), 5000, '使用量读取超时')
		.then(function (resp) {
			resp = resp || {};
			if (resp.success === false) {
				return { success: false, error: resp.error || '读不到使用量' };
			}
			return { success: true, usage: normalizeUsage(resp) };
		})
		.catch(function (err) {
			return { success: false, error: (err && err.message) || '读不到使用量' };
		});
}

/*
 * 使用量控制（清零 / 开关持久化 / 改自动清零日）。
 * day 仅在 set_reset_day 时使用（每月几号，1~31）。
 */
function fetchUsageCtl(action, day, source) {
	/* day 只在 set_reset_day、source 只在 set_source 时有效；
	 * 其余动作传 undefined，LuCI 会省略该参数 */
	var d = (day == null) ? undefined : (Number(day) || 0);
	var s = (source == null) ? undefined : (source === 'modem' ? 'modem' : 'netdev');
	return withTimeout(rpcUsageCtl(action, d, s), 5000, '使用量操作超时')
		.then(function (resp) {
			resp = resp || {};
			if (resp.success === false) {
				return { success: false, error: resp.error || '使用量操作失败' };
			}
			return { success: true, usage: normalizeUsage(resp) };
		})
		.catch(function (err) {
			return { success: false, error: (err && err.message) || '使用量操作失败' };
		});
}

/*
 * 取模组与路由器之间的 USB 链路速率（Mbps，sysfs 自动识别）。
 * 返回 Promise<{success, found, speed_mbps, product, version}>。
 */
function fetchUsb() {
	return withTimeout(rpcUsb(), 4000, 'USB 信息读取超时')
		.then(function (resp) {
			resp = resp || {};
			if (resp.success === false) {
				return { success: false, error: (resp && resp.error) || '读不到 USB 信息' };
			}
			return {
				success: true,
				found: !!Number(resp.speed_mbps),
				speed_mbps: Number(resp.speed_mbps) || 0,
				product: resp.product || '',
				version: resp.version || ''
			};
		})
		.catch(function (err) {
			return { success: false, error: (err && err.message) || 'USB 信息读取失败' };
		});
}

/*
 * USB 速率（Mbps）格式化成人话：5000 → "5.0 Gbps（USB 3.0）"。
 * sysfs 的 speed 单位为 Mbps，对应 USB 规范速率：
 *   12 → USB 1.x  480 → USB 2.0  5000 → USB 3.0  10000 → USB 3.1  20000 → USB 3.2
 */
function usbSpeedText(mbps) {
	var m = Number(mbps) || 0;
	if (m <= 0) return '';
	var g = (m / 1000).toFixed(1);
	var rate = m >= 1000 ? g + ' Gbps' : Math.round(m) + ' Mbps';
	var spec = '';
	if (m === 12) spec = 'USB 1.x';
	else if (m === 480) spec = 'USB 2.0';
	else if (m === 5000) spec = 'USB 3.0';
	else if (m === 10000) spec = 'USB 3.1';
	else if (m === 20000) spec = 'USB 3.2';
	return spec ? rate + '（' + spec + '）' : rate;
}

var Mt5700d = {
	client: atClient(),
	netRate: fetchNetRate,
	usage: fetchUsage,
	usageCtl: fetchUsageCtl,
	usb: fetchUsb,
	usbSpeedText: usbSpeedText,
	extractATData: extractATData,
	extractATDataMultiline: extractATDataMultiline,
	convertRsrp: convertRsrp,
	convertRsrq: convertRsrq,
	convertSinr: convertSinr,
	convertRssi: convertRssi,
	convertEcio: convertEcio,
	calculateSignalPercent: calculateSignalPercent,
	hexToIP: hexToIP,
	parseTemperature: parseTemperature,
	formatFlow: formatFlow,
	formatDuration: formatDuration,
	serverClock: serverClock,
	parseHCSQ: parseHCSQ,
	parseMONSC: parseMONSC,
	parseHFREQINFO: parseHFREQINFO,
	parseNRSSBID: parseNRSSBID,
	sysModeName: sysModeName,
	parsePDCP: parsePDCP,
	parseRawData: parseRawData,
	psRegText: psRegText,
	operatorFromCode: operatorFromCode,
	bandName: bandName,
	uci: AtUci
};

/* LuCI factory 必须返回 Class 子类；挂 window.Mt5700d 供页面使用 */
var Mt5700dClass = L.Class.extend(Mt5700d);
if (typeof window !== 'undefined') {
	window.Mt5700d = new Mt5700dClass();
}
return Mt5700dClass;
