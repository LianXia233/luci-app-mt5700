// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require mt5700d/rpc';
'require mt5700d/parse';
'require mt5700d/ui';
'require mt5700d/mt5700';
/* global L, Mt5700d, Parse, Ui, Mt5700 */

/**
 * 网络设置页面：LTE/NR 锁频、邻区扫描（MONNC）、
 * 5G 选项（C5GOPTION）、网络拒绝原因（^REJINFO 主动上报）。
 * 锁频应用流程：一次后端原子事务（CFUN=0 → 锁频 → CFUN=1 → 回读核验 +
 * 失败强制回滚射频），前端不再逐条发 CFUN，避免 2s 超时与后台命令插队。
 */

return L.view.extend({
		/* 自定义 DOM 页面（非 CBI Map）：禁用 LuCI 默认底栏，避免遮挡卡片并防止误触全局 UCI 应用 */
		handleSave: null,
		handleSaveApply: null,
		handleReset: null,
	render: function () {
		var self = this;
		var page = Mt5700.page('网络设置', '锁频策略、邻区探测与 5G 独立组网参数', 'network_settings', '射频频段 · 锁频策略');
		var body = page._body;


		/* ---------- 锁频编辑器状态 ---------- */
		/* 移动性默认软锁 1：锁 Band(type=3) 强制 1；锁频点/锁小区默认也允许重选，
		 * 需要钉死小区时再手动选 0，避免默认就锁死导致无法注网（Issue #68）。 */
		var lockState = {
			lteType: 0, lteMobility: 1, lteItems: [{}],
			nrType: 0, nrMobility: 1, nrItems: [{}]
		};

		/* LTE 锁频 + NR 锁频：表单相近且各自不高，双列并排省掉两整行占位 */
		var rowLock = E('div', { 'class': 'mt5700-grid mt5700-grid-2' });
		body.appendChild(rowLock);

		var lteCard = Mt5700.card('LTE 锁频', '锁定频段/频点/小区；应用时会自动切换飞行模式使配置生效');
		var lteBody = E('div');
		lteCard._body.appendChild(lteBody);
		rowLock.appendChild(lteCard);

		var nrCard = Mt5700.card('NR 锁频', 'NR 锁频需单板支持 NR，SCS 未指定时按频段自动推断');
		var nrBody = E('div');
		nrCard._body.appendChild(nrBody);
		rowLock.appendChild(nrCard);

		/* ---------- 自动刷新定时器（回调仅在展开开关后被触发） ---------- */
		var autoTimer = null;

		/* 邻区操作就位：扫描 / 自动刷新收进邻区卡片头部（原先挂在页面最底部，
		 * 与所控卡片隔了整屏距离，移动端尤其容易漏找） */
		var scanBtn = Mt5700.primaryButton('扫描邻区', scanNeighbors);
		var neighActions = E('div', { 'class': 'mt5700-card-extra-actions' });
		var ar = Ui.autoRefresh(function (enabled, interval) {
			if (autoTimer) { clearInterval(autoTimer); autoTimer = null; }
			if (enabled) autoTimer = Ui.interval(interval * 1000, scanNeighbors);
		});
		neighActions.appendChild(scanBtn);
		neighActions.appendChild(ar.el);

		var neighCard = Mt5700.card('邻区扫描', 'AT^MONNC 查询当前邻区，可自动刷新', neighActions);
		var neighBody = E('div');
		neighCard._body.appendChild(neighBody);
		body.appendChild(neighCard);

		/* 5G 选项 + 网络拒绝：双列并排 */
		var rowOpt = E('div', { 'class': 'mt5700-grid mt5700-grid-2' });
		body.appendChild(rowOpt);

		var optCard = Mt5700.card('5G 选项', 'NR SA 支持 / DC 模式 / 接入模式');
		var optBody = E('div', { 'class': 'mt5700-opt-list' });
		optCard._body.appendChild(optBody);
		rowOpt.appendChild(optCard);

		/* ---------- 网络拒绝原因（^REJINFO 主动上报） ---------- */

		var rejectCard = Mt5700.card('网络拒绝', '^REJINFO 主动上报的网络拒绝原因（注册失败时实时更新）');
		var rejectBody = E('div');
		rejectCard._body.appendChild(rejectBody);
		rowOpt.appendChild(rejectCard);
		var lastReject = null;

		function renderReject() {
			rejectBody.innerHTML = '';
			if (!lastReject) {
				rejectBody.appendChild(Mt5700.empty('尚无网络拒绝上报'));
				return;
			}
			var r = lastReject;
			rejectBody.appendChild(E('div', { 'class': 'mt5700-hint' },
				'网络拒绝：' + r.rejectTypeText + '（' + r.causeText + '）'));
			rejectBody.appendChild(E('div', { 'class': 'mt5700-hint' },
				r.ratText + ' · PLMN ' + r.plmn + ' · ' + r.domainText + ' · 小区 ' + (r.cellId || '—')));
			rejectBody.appendChild(E('div', { 'class': 'mt5700-hint' },
				'原始原因值 #' + r.originalCause + ' · LAC ' + (r.lac || '—') + ' · RAC ' + (r.rac || '—') +
				(r.esmCause !== undefined ? ' · ESM 原因 #' + r.esmCause : '') +
				/* 上报时刻取后端 nettime 的 epoch（r.at），不用浏览器时钟；
				 * 老后端没有该字段时据实显示"时间未知"。 */
				' · ' + (Mt5700d.serverClock(r.at) || '时间未知')));
		}
		renderReject();

		var rejectHandler = function (resp) {
			if (!resp || resp.type !== 'urc_data' || !resp.data) return;
			if (resp.data.type === 'REJINFO' && resp.data.parsed) {
				lastReject = resp.data.parsed;
				renderReject();
			}
		};
		Mt5700d.client.subscribe(rejectHandler);

		/* ---------- 锁频编辑器 ---------- */

		var TYPE_OPTIONS = Parse.LOCK_TYPES;
		var SCS_OPTIONS = Parse.SCS_TYPES;

		function bandOptionsFor(kind) {
			return kind === 'lte' ? Parse.LTE_BANDS : Parse.NR_BANDS;
		}

		function lockEditor(kind) {
			var wrap = E('div', { 'class': 'mt5700-lock-editor' });
			var typeSel = Mt5700.select(TYPE_OPTIONS.map(function (o) {
				return { label: o.label, value: String(o.value) };
			}), String(lockState[kind + 'Type']));
			typeSel.addEventListener('change', function () {
				lockState[kind + 'Type'] = parseInt(typeSel.value, 10);
				renderItems();
			});
			/* 锁频类型 + 移动性限制：PC 双列并排（窄屏自动单列），减少纵向堆叠 */
			var headRow = E('div', { 'class': 'mt5700-lock-inline' });
			headRow.appendChild(Mt5700.formGroup('锁频类型', typeSel));

			var mobWrap = E('div');
			headRow.appendChild(mobWrap);
			wrap.appendChild(headRow);

			var itemsWrap = E('div', { 'class': 'mt5700-lock-items' });
			wrap.appendChild(itemsWrap);

			var addBtn = Mt5700.button('+ 添加', function () {
				var items = lockState[kind + 'Items'];
				if (items.length >= Parse.MAX_LOCK_ITEMS) {
					Mt5700.warning(kind.toUpperCase() + ' 最多只能锁 ' + Parse.MAX_LOCK_ITEMS + ' 组');
					return;
				}
				items.push({});
				renderItems();
			}, 'ghost');
			wrap.appendChild(addBtn);

			function rowFor(item, index) {
				var row = E('div', { 'class': 'mt5700-lock-item' });

				var bandOpts = [{ label: '（未选择）', value: '' }].concat(bandOptionsFor(kind).map(function (b) {
					return { label: b.label, value: String(b.value) };
				}));
				var bandSel = Mt5700.select(bandOpts, String(item.band == null ? '' : item.band));
				bandSel.addEventListener('change', function () {
					item.band = bandSel.value ? Number(bandSel.value) : null;
				});
				row.appendChild(bandSel);

				var arfcn = Mt5700.input('text', '频点 ARFCN', item.arfcn != null ? String(item.arfcn) : '');
				arfcn.addEventListener('input', function () { item.arfcn = arfcn.value.trim(); });
				row.appendChild(arfcn);

				if (kind === 'nr') {
					var scsOpts = [{ label: '（自动）', value: '' }].concat(SCS_OPTIONS.map(function (o) {
						return { label: o.label, value: String(o.value) };
					}));
					var scs = Mt5700.select(scsOpts, String(item.scs == null ? '' : item.scs));
					scs.addEventListener('change', function () {
						item.scs = scs.value ? Number(scs.value) : null;
					});
					row.appendChild(scs);
				}

				var pci = Mt5700.input('text', 'PCI', item.pci != null ? String(item.pci) : '');
				pci.addEventListener('input', function () { item.pci = pci.value.trim(); });
				row.appendChild(pci);

				var del = Mt5700.button('删除', function () {
					lockState[kind + 'Items'].splice(index, 1);
					if (!lockState[kind + 'Items'].length) lockState[kind + 'Items'].push({});
					renderItems();
				}, 'danger');
				row.appendChild(del);
				return row;
			}

			function renderItems() {
				itemsWrap.innerHTML = '';
				var type = lockState[kind + 'Type'];
				var items = lockState[kind + 'Items'];
				mobWrap.innerHTML = '';
				if (type === 3) {
					/* 锁 Band 不能用硬锁：forbidFlag=0 会把模组钉死在单一小区，
					 * CFUN 软重启后无法重新驻留，表现为无法注网（Issue #68）。
					 * 这里固定 1，并隐藏下拉，避免用户误选导致掉网。 */
					lockState[kind + 'Mobility'] = 1;
					mobWrap.appendChild(E('div', { 'class': 'mt5700-hint' },
						'锁 Band 自动允许频段内小区重选与切换（forbidFlag=1），避免锁死小区后无法注网'));
				} else if (type === 1 || type === 2) {
					/* 手册 13.12.3 / 13.13.3：第二个参数是 <forbidFlag>「禁止移动性 flag」，
					 * 只有两个合法值 —— 0 = 不允许重选和切换（锁死），1 = 允许重选和切换。
					 * 早先这里做成「低/中/高移动性」三档：2 是手册外的取值（模组会报错），
					 * 名称也把语义讲偏了。 */
					var mobSel = Mt5700.select([
						{ label: '允许重选和切换（软锁）', value: '1' },
						{ label: '不允许重选和切换（硬锁）', value: '0' }
					], String(lockState[kind + 'Mobility']));
					mobSel.addEventListener('change', function () { lockState[kind + 'Mobility'] = parseInt(mobSel.value, 10); });
					mobWrap.appendChild(Mt5700.formGroup('移动性限制', mobSel));
				}
				if (type === 1 || type === 2) {
					for (var i = 0; i < items.length; i++) itemsWrap.appendChild(rowFor(items[i], i));
				} else if (type === 3) {
					for (var j = 0; j < items.length; j++) {
						var row = E('div', { 'class': 'mt5700-lock-item' });
						var bandOpts2 = [{ label: '（未选择）', value: '' }].concat(bandOptionsFor(kind).map(function (b) {
							return { label: b.label, value: String(b.value) };
						}));
						var bandSel2 = Mt5700.select(bandOpts2, String(items[j].band == null ? '' : items[j].band));
						bandSel2.addEventListener('change', function (idx) {
							return function () { items[idx].band = bandSel2.value ? Number(bandSel2.value) : null; };
						}(j));
						row.appendChild(bandSel2);
						var del2 = Mt5700.button('删除', function (idx) {
							return function () {
								lockState[kind + 'Items'].splice(idx, 1);
								if (!lockState[kind + 'Items'].length) lockState[kind + 'Items'].push({});
								renderItems();
							};
						}(j), 'danger');
						row.appendChild(del2);
						itemsWrap.appendChild(row);
					}
				} else {
					itemsWrap.appendChild(Mt5700.empty('锁频类型为「关闭」时不需配置参数'));
				}
			}

			var applyBtn = Mt5700.primaryButton('应用 ' + kind.toUpperCase() + ' 锁频', function () { applyLock(kind); });
			wrap.appendChild(Mt5700.panelActions(applyBtn));
			renderItems();
			return wrap;
		}

		lteBody.appendChild(lockEditor('lte'));
		nrBody.appendChild(lockEditor('nr'));

		/* 刷新锁频：回读当前锁频/5G 选项并重绘表单，紧贴锁频编辑器放置（原页面底部） */
		body.insertBefore(Mt5700.panelActions(
			Mt5700.button('刷新锁频', function () { fetchCurrent(); }, 'ghost')
		), neighCard);

		/* ---------- 锁频响应解析 ---------- */

		function parseLockResponse(raw, prefix) {
			var lines = String(raw).split('\n').map(function (l) { return l.trim(); })
				.filter(function (l) { return l && l.indexOf('OK') < 0 && l.indexOf('AT') !== 0; });
			var head = -1;
			for (var i = 0; i < lines.length; i++) {
				if (lines[i].indexOf(prefix) === 0) { head = i; break; }
			}
			if (head < 0) return null;
			var typeMatch = lines[head].match(new RegExp(prefix.replace('^', '\\^') + ':\\s*(\\d+)'));
			if (!typeMatch) return null;
			var lockType = Number(typeMatch[1]);
			/* 未锁频时不要把表单刷回硬锁 0：默认保持软锁 1，避免下次锁 Band 误用硬锁。 */
			if (lockType === 0) return { lockType: 0, mobility: 1, items: [{}] };
			var nm = (lines[head + 1] || '0,0').split(',').map(Number);
			var mobility = nm[0], num = nm[1];
			var items = [];
			for (var j = 0; j < num; j++) {
				var parts = (lines[head + j + 2] || '').split(',').map(function (v) { return v ? Number(v) : undefined; });
				if (prefix === '^LTEFREQLOCK') {
					items.push({ band: parts[0], arfcn: parts[1] != null ? String(parts[1]) : undefined, pci: parts[2] != null ? String(parts[2]) : undefined });
				} else {
					items.push({ band: parts[0], arfcn: parts[1] != null ? String(parts[1]) : undefined, scs: parts[2], pci: parts[3] != null ? String(parts[3]) : undefined });
				}
			}
			return { lockType: lockType, mobility: mobility, items: items.length ? items : [{}] };
		}

		/* ---------- 应用锁频（后端原子事务） ---------- */

		function lockParams(kind, type, mobility, items) {
			var l = Parse.toLockLists(kind, type, items);
			return {
				kind: kind,
				type: type,
				/* type=3 强制软锁：前端与后端双重兜底 */
				mobility: type === 3 ? 1 : mobility,
				bands: l.bands,
				arfcns: l.arfcns,
				scs_types: l.scs_types,
				pcis: l.pcis,
				toggle_airplane: true
			};
		}

		function reportLockFailure(label, res) {
			var detail = (res && (res.failedDetail || res.error)) || '锁频设置失败';
			var at = res && res.failedAt ? '（失败步骤：' + res.failedAt + '）' : '';
			var radio = res && res.radioRecovered === false
				? '；射频未确认恢复，请检查 AT+CFUN? 或手动执行 AT+CFUN=1'
				: '';
			Mt5700.error(label + '锁频失败：' + detail + at + radio);
		}

		var busy = false;
		function applyLock(kind) {
			if (busy) return;
			busy = true;
			var label = kind.toUpperCase();
			var params;
			try {
				params = lockParams(kind, lockState[kind + 'Type'], lockState[kind + 'Mobility'], lockState[kind + 'Items']);
			} catch (err) {
				Mt5700.error(err.message || '锁频参数错误');
				busy = false;
				return;
			}
			Mt5700.info('正在应用 ' + label + ' 锁频（后端原子事务：切换射频并核验状态）…');
			Mt5700d.client.lockFreq(params).then(function (res) {
				if (!res || !res.success) {
					reportLockFailure(label, res);
				} else {
					Mt5700.success(label + '锁频设置成功（射频与锁频状态已核验）');
				}
				return fetchCurrent();
			}).catch(function (err) {
				Mt5700.error(err.message || '锁频设置失败');
			}).then(function () { busy = false; });
		}

		/* ---------- 查询当前锁频 ---------- */

		function fetchCurrent() {
			var chain = Promise.resolve();
			chain = chain.then(function () {
				return Mt5700d.client.sendCommand('AT^LTEFREQLOCK?').then(function (res) {
					if (res.success && res.data) {
						var parsed = parseLockResponse(res.data, '^LTEFREQLOCK');
						if (parsed) {
							lockState.lteType = parsed.lockType;
							lockState.lteMobility = parsed.mobility;
							lockState.lteItems = parsed.items;
						}
					}
				});
			});
			chain = chain.then(function () {
				return Mt5700d.client.sendCommand('AT^NRFREQLOCK?').then(function (res) {
					if (res.success && res.data) {
						var parsed = parseLockResponse(res.data, '^NRFREQLOCK');
						if (parsed) {
							lockState.nrType = parsed.lockType;
							lockState.nrMobility = parsed.mobility;
							lockState.nrItems = parsed.items;
						}
					}
				});
			});
			chain = chain.then(query5G);
			chain = chain.then(function () {
				// 回填锁频表单：查询后按最新值重新渲染
				lteBody.innerHTML = '';
				lteBody.appendChild(lockEditor('lte'));
				nrBody.innerHTML = '';
				nrBody.appendChild(lockEditor('nr'));
			});
			return chain;
		}

		/* ---------- 5G 选项 ---------- */

		function query5G() {
			return Ui.sleep(200).then(function () {
				return Mt5700d.client.sendCommand('AT^C5GOPTION?');
			}).then(function (res) {
				optBody.innerHTML = '';
				if (res.success && res.data) {
					var m = String(res.data).match(/\^C5GOPTION:\s*(\d+),(\d+),(\d+)/);
					if (m) {
						/* 文案严格按手册 13.17.3 的三项定义：
						 *   <nr_sa_support_flag> 0=不支持 NR 以 SA 工作 / 1=支持
						 *   <nr_dc_mode>         0=不支持辅连接 / 1=仅 EN-DC /
						 *                          2=仅 NEDC（暂不支持）/ 3=两者（暂不支持）
						 *   <5gc_access_mode>    0=不允许接入 5GC / 1=仅允许 **NR** 接入 5GC /
						 *                          2=仅允许 **LTE** 接入 5GC（暂不支持）/ 3=两者（暂不支持）
						 * 早先把 1 写成「5G NSA」、2 写成「5G SA」，正好把 NR/LTE 谁接 5GC
						 * 说反了（NR 接 5GC 才是 SA），会把用户的制式判断带到沟里。
						 * 本页面只查询不写入（插件从未下发过 AT^C5GOPTION=）。 */
						var saLabels = { 0: '不支持 NR 以 SA 工作', 1: '支持 NR 以 SA 工作' };
						var dcLabels = { 0: '不支持辅连接', 1: '仅支持 EN-DC', 2: '仅支持 NEDC（模组暂不支持）', 3: 'EN-DC 与 NEDC（模组暂不支持）' };
						var gcLabels = { 0: '不允许接入 5GC', 1: '仅允许 NR 接入 5GC', 2: '仅允许 LTE 接入 5GC（模组暂不支持）', 3: '允许 LTE 与 NR 接入 5GC（模组暂不支持）' };
						var items = [
							{ label: 'NR SA 支持', value: saLabels[m[1]] || m[1] },
							{ label: 'NR DC 模式', value: dcLabels[m[2]] || m[2] },
							{ label: '允许接入 5GC 的制式', value: gcLabels[m[3]] || m[3] }
						];
						/* 键值行排版：长句语义值右对齐换行，不再撑成大字号 metric；
						 * 底部附原始返回值，便于对标手册 13.17.3 排障 */
						for (var i = 0; i < items.length; i++) {
							optBody.appendChild(Mt5700.optRow(items[i].label, items[i].value));
						}
						optBody.appendChild(Mt5700.rawValue('AT^C5GOPTION', m[1] + ',' + m[2] + ',' + m[3]));
						return;
					}
				}
				optBody.appendChild(Mt5700.empty('暂无 5G 选项信息'));
			});
		}

		/* ---------- 邻区扫描 ---------- */

		var neighbors = [];
		var scanning = false;

		function renderNeighbors() {
			neighBody.innerHTML = '';
			if (!neighbors.length) {
				/* 无数据只渲染空态组件：连表格一起画会出现「暂无数据」行 +
				 * 空态立绘双重占位，手机端白白多出一整块高度 */
				neighBody.appendChild(Mt5700.empty('暂无邻区数据，点击「扫描邻区」'));
				return;
			}
			var rows = [];
			for (var i = 0; i < neighbors.length; i++) {
				var c = neighbors[i];
				var lockBtn = Mt5700.button('锁定', function (idx) {
					return function () { lockCell(neighbors[idx]); };
				}(i), 'primary');
				rows.push([
					c.type,
					c.band != null ? (c.type === 'NR' ? 'n' + c.band : 'B' + c.band) : '—',
					c.arfcn,
					String(c.pci),
					c.rsrp != null ? c.rsrp + (typeof c.rsrp === 'number' ? ' dBm' : '') : '—',
					c.rsrq != null ? String(c.rsrq) : '—',
					c.sinr != null ? String(c.sinr) : '—',
					lockBtn
				]);
			}
			/* className 供移动端紧凑堆叠（mt5700.css v2.46.4）定向命中 */
			neighBody.appendChild(Mt5700.table(
				['制式', '频段', 'ARFCN', 'PCI', 'RSRP', 'RSRQ', 'SINR', '操作'],
				rows,
				{ striped: true, className: 'mt5700-table-neighbor' }
			));
		}
		renderNeighbors();

		// 由频点反推频段：映射表统一收敛在 Parse.bandFromArfcn（单一来源）；
		// 本页锁频命令需要 Number|null 契约（null → 提示手动选择频段）
		function getBandFromArfcn(kind, arfcn) {
			var b = Parse.bandFromArfcn(kind, arfcn);
			return b === '' ? null : Number(b);
		}

		/* 邻区测量值取值（手册 13.10.3）：
		 *   · 留空/非数字 → null —— 手册明确「没有为参数获取有效值，该参数将留空」，
		 *     当 0 显示会变成「-0 dBm 满格」的假读数；
		 *   · NR 三个无效哨兵 -1256 / -348 / -188 → null（invalid 传绝对值）；
		 *   · 部分固件按 8 倍上报测量值，超出该字段量程（maxAbs）时 ÷8 还原。
		 */
		function ncMeasure(raw, maxAbs, invalid) {
			var t = String(raw == null ? '' : raw).trim();
			if (t === '') return null;
			var n = Number(t);
			if (!isFinite(n)) return null;
			if (invalid != null && Math.abs(n) === invalid) return null;
			if (maxAbs != null && Math.abs(n) > maxAbs) return parseFloat((n / 8).toFixed(1));
			return n;
		}

		function scanNeighbors() {
			if (scanning) return;
			scanning = true;
			scanBtn.disabled = true;
			Mt5700d.client.sendCommand('AT^MONNC').then(function (res) {
				var cells = [];
				if (res.success && res.data) {
					String(res.data).split('\n').forEach(function (line) {
						if (line.indexOf('^MONNC:') !== 0) return;
						var matched = line.match(/\^MONNC:\s*(\w+)(?:,(.+))?/);
						if (!matched || matched[1] === 'NONE') return;
						var type = matched[1];
						var values = (matched[2] || '').split(',').map(function (v) { return v.trim().replace(/"/g, ''); });
						if (type === 'LTE') {
							/* 手册 13.10.3：LTE 邻区 = <ARFCN>(十进制 0~39649)、<PCI>(**十进制** 0~503)、
							 * <RSRP>(-144~-28)、<RSRQ>(-44~3)、<RXLEV>(-130~0)。
							 * 十六进制的 PCI 只有 NR 才有；按 16 进制读 LTE 的十进制 "25"
							 * 会得到 37，锁频时就把用户锁到别的小区上。 */
							var arfcnL = values[0];
							cells.push({
								type: type, arfcn: arfcnL, pci: parseInt(values[1], 10),
								rsrp: ncMeasure(values[2], 144), rsrq: ncMeasure(values[3], 44), sinr: null,
								rssi: ncMeasure(values[4], 130),
								band: getBandFromArfcn('LTE', parseInt(arfcnL, 10))
							});
						} else if (type === 'NR') {
							/* 手册 13.10.3：NR 邻区 = <ARFCN-NR>(十进制 0~2279166)、
							 * <PCI>(十六进制 0~0x3EF)、<RSRP>(-156~-31，无效 -1256)、
							 * <RSRQ>(-43~20，无效 -348)、<SINR>(-23~40，无效 -188)。
							 * 个别固件把测量值按 8 倍上报，超出量程时再还原一次。 */
							var arfcnN = values[0];
							cells.push({
								type: type, arfcn: arfcnN, pci: parseInt(values[1], 16),
								rsrp: ncMeasure(values[2], 156, 1256), rsrq: ncMeasure(values[3], 43, 348),
								sinr: ncMeasure(values[4], 40, 188), rssi: null,
								band: getBandFromArfcn('NR', parseInt(arfcnN, 10))
							});
						}
						/* GSM / WCDMA 邻区按手册 13.10.3 也可能出现在 L 下，
						 * 但本插件的锁频命令只有 LTE/NR 两种（13.12/13.13），
						 * 展示一排无法锁定的 2G/3G 邻区只会误导，故不列出。 */
					});
				}
				neighbors = cells;
				renderNeighbors();
			}).catch(function () {
				Mt5700.error('扫描邻区失败');
			}).then(function () {
				scanning = false;
				scanBtn.disabled = false;
			});
		}

		function lockCell(cell) {
			if (busy) return;
			busy = true;
			var kind = cell.type === 'LTE' ? 'lte' : 'nr';
			var params;
			try {
				if (cell.band == null) throw new Error('无法由频点 ' + cell.arfcn + ' 判断频段，请在上方锁频表单中手动选择');
				var arfcn = String(cell.arfcn).trim();
				if (!/^\d+$/.test(arfcn)) throw new Error(cell.type + ' 频点必须为整数');
				var pci = String(cell.pci).trim();
				if (!/^\d+$/.test(pci)) throw new Error(cell.type + ' PCI 必须为整数');
				var scs = cell.scs != null ? cell.scs : Parse.getDefaultScsType(cell.band);
				/* 锁小区(type=2)保留 forbidFlag=0 钉住指定 PCI，但同样走后端原子事务：
				 * 保证 CFUN=0/1 间隔 >1s、10s 预算、回读确认与失败回滚。 */
				params = {
					kind: kind,
					type: 2,
					mobility: 0,
					bands: String(cell.band),
					arfcns: arfcn,
					scs_types: kind === 'nr' ? String(scs) : '',
					pcis: pci,
					toggle_airplane: true
				};
			} catch (err) {
				Mt5700.error(err.message);
				busy = false;
				return;
			}
			Mt5700.info('正在锁定 ' + cell.type + ' PCI ' + cell.pci + '（后端原子事务）…');
			Mt5700d.client.lockFreq(params).then(function (res) {
				if (!res || !res.success) {
					reportLockFailure('', res);
				} else {
					Mt5700.success('已锁定 ' + cell.type + ' PCI ' + cell.pci);
				}
				return fetchCurrent();
			}).catch(function (err) {
				Mt5700.error(err.message || '锁定失败');
			}).then(function () { busy = false; });
		}

		/* ---------- 初始化 ---------- */

		Ui.startup(body, function () {
			fetchCurrent();
		});

		/* 离开本页（hash 路由切换）时退订推送；autoTimer 走 Ui.interval 已随切页自动 clear。
		 * LuCI view 无 dispose 钩子，原先的 _dispose 从不执行 */
		Ui.onLeave(function () { Mt5700d.client.unsubscribe(rejectHandler); });

		return page;
	}
});
