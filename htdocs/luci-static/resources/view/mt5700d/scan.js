// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require mt5700d/rpc';
'require mt5700d/parse';
'require mt5700d/ui';
'require mt5700d/mt5700';
/* global L, Mt5700d, Parse, Ui, Mt5700 */

/**
 * 全网扫频页面：
 * - 筛选：接入技术 / PLMN / 频段 / 频点 / PCI / 子载波间隔，命令按手册约束构建
 * - 异步扫描：服务端推送 cellscan 状态（running 逐行 / done / aborted / error）
 * - 页面刷新时通过 AT^CELLSCAN=STATE 恢复扫描中状态
 * - 结果一键锁定（转成 LTEFREQLOCK / NRFREQLOCK）
 * - 扫描期间模组被独占，离开页面时主动收掉本页发起的扫频
 *
 * 注意：扫频结果是异步推送的，不能用单条 AT 命令的返回值当结果
 * （若在此处取值就会得到「扫描无结果」的错误结论）。
 */

return L.view.extend({
		/* 自定义 DOM 页面（非 CBI Map）：禁用 LuCI 默认底栏，避免遮挡卡片并防止误触全局 UCI 应用 */
		handleSave: null,
		handleSaveApply: null,
		handleReset: null,
	render: function () {
		var self = this;
		var page = Mt5700.page('全网扫频', '基站探测、频段/频点/PCI 扫描与一键锁定，支持无卡探测', 'scan', '基站探测 · 载波扫描');
		var body = page._body;


		var filter = { rat: '', plmn: '', freq: '', pci: '', band: '', scs: '' };
		var scanning = false;
		var startedRef = false;
		var cells = [];
		var note = '';

		/* ---------- 筛选卡片 ---------- */
		var filterCard = Mt5700.card('扫频条件', '扫描期间模组被独占，其它操作请先取消');
		var filterBody = E('div', { 'class': 'mt5700-grid mt5700-grid-2' });
		filterCard._body.appendChild(filterBody);
		body.appendChild(filterCard);

		var RAT_OPTIONS = [
			{ value: '', label: '全部制式' },
			{ value: '2', label: 'LTE' },
			{ value: '3', label: 'NR' },
			{ value: '1', label: 'WCDMA' }
		];

		var ratSel = Mt5700.select(RAT_OPTIONS, '');
		ratSel.addEventListener('change', function () {
			filter.rat = ratSel.value;
			if (filter.rat !== '3') { filter.scs = ''; scsSel.value = ''; }
			var curBand = filter.band;
			syncBandOptions();
			bandSel.value = curBand || '';
			filter.band = bandSel.value;
			scsField.style.display = filter.rat === '3' ? '' : 'none';
		});

		var plmnInput = Mt5700.input('text', '46000');
		plmnInput.addEventListener('input', function () { filter.plmn = plmnInput.value; });

		var bandSel = Mt5700.select([{ value: '', label: '全频段' }], '');
		bandSel.addEventListener('change', function () { filter.band = bandSel.value; });

		var freqInput = Mt5700.input('text', '留空则不限');
		freqInput.addEventListener('input', function () { filter.freq = freqInput.value; });

		var pciInput = Mt5700.input('text', '留空则不限');
		pciInput.addEventListener('input', function () { filter.pci = pciInput.value; });

		var scsSel = Mt5700.select([{ value: '', label: '不限' }].concat(
			Parse.SCS_TYPES.map(function (o) { return { value: String(o.value), label: o.label }; })
		), '');
		scsSel.addEventListener('change', function () { filter.scs = scsSel.value; });

		var scsField = Mt5700.formGroup('子载波间隔', scsSel, 'NR 指定频点或 PCI 时必填');
		scsField.style.display = 'none';

		filterBody.appendChild(Mt5700.formGroup('接入技术', ratSel));
		filterBody.appendChild(Mt5700.formGroup('PLMN', plmnInput, '留空扫描所有运营商，例如 46000'));
		filterBody.appendChild(Mt5700.formGroup('频段', bandSel, '与频点二选一，留空则全频段扫描'));
		filterBody.appendChild(Mt5700.formGroup('频点', freqInput, '指定频点时必须选择接入技术'));
		filterBody.appendChild(Mt5700.formGroup('PCI', pciInput, '需同时指定频点，仅 LTE/NR 支持'));
		filterBody.appendChild(scsField);

		function syncBandOptions() {
			var opts = filter.rat === '3' ? Parse.NR_BANDS : Parse.LTE_BANDS;
			var cur = bandSel.value;
			bandSel.innerHTML = '';
			var empty = document.createElement('option');
			empty.value = ''; empty.textContent = '全频段';
			bandSel.appendChild(empty);
			opts.forEach(function (b) {
				var opt = document.createElement('option');
				opt.value = String(b.value); opt.textContent = b.label;
				bandSel.appendChild(opt);
			});
			if (cur && bandSel.querySelector('option[value="' + cur + '"]')) bandSel.value = cur;
		}
		syncBandOptions();

		/* ---------- 操作按钮 ---------- */
		var startBtn = Mt5700.primaryButton('开始扫描', function () { start(); });
		var cancelBtn = Mt5700.dangerButton('取消扫描', function () { cancel(); });
		cancelBtn.style.display = 'none';
		filterBody.appendChild(Mt5700.panelActions(startBtn, cancelBtn));

		var noteEl = E('div', { 'class': 'mt5700-hint' });
		filterCard._body.appendChild(noteEl);

		/* ---------- 结果卡片 ---------- */
		var resultCard = Mt5700.card('扫描结果', '扫描到的邻区列表，可一键锁定');
		var resultBody = E('div');
		resultCard._body.appendChild(resultBody);
		body.appendChild(resultCard);

		function renderNote() {
			noteEl.textContent = note;
			noteEl.style.display = note ? '' : 'none';
		}

		function signalText(cell) {
			if (cell.rsrp != null) return cell.rsrp + ' dBm';
			if (cell.rxlev != null) return cell.rxlev + ' dBm';
			return '—';
		}

		function render() {
			renderNote();
			resultBody.innerHTML = '';
			if (!cells.length) {
				resultBody.appendChild(Mt5700.empty(scanning ? '扫描中…' : '暂无扫描结果'));
				return;
			}
			var rows = cells.map(function (cell) {
				var lockable = (cell.ratName === 'LTE' || cell.ratName === 'NR')
					&& cell.band != null && cell.freq != null && cell.pci != null;
				var lockBtn = Mt5700.button('锁定', function () { lockCell(cell); }, 'secondary');
				lockBtn.disabled = scanning || !lockable;
				return [
					cell.ratName || '—',
					cell.plmn || '—',
					cell.band != null ? (cell.ratName === 'NR' ? 'n' + cell.band : 'B' + cell.band) : '—',
					cell.freq != null ? String(cell.freq) : '—',
					cell.pci != null ? String(cell.pci) : '—',
					signalText(cell),
					cell.sinr != null ? String(cell.sinr) : '—',
					lockBtn
				];
			});
			resultBody.appendChild(Mt5700.table(
				['制式', 'PLMN', '频段', '频点', 'PCI', '信号', 'SINR', '操作'], rows, { striped: true }
			));
		}

		/* ---------- 动作 ---------- */
		/* 手册 16.4.1/16.4.5：^NDISSTATQRY? 回 "^NDISSTATQRY: <cid>,<stat>,…"，
		 * 首字段是 CID、第二字段才是状态（1=已连接）。按首字段判「已激活」的话，
		 * 只要模组带 CID 1 这一行就永远弹「扫频会断网」的确认框，反过来
		 * CID 1 已断开（1,0,…）时也一样判为激活 —— 解析口径统一在
		 * Parse.parseNdisStat（与拨号页共用一条，这里取第二字段）。 */
		function ndisDataActive(res) {
			if (!res || !res.success || !res.data) return false;
			return Parse.parseNdisStat(res.data) === '1';
		}

		function start() {
			var built = Parse.buildScanCommand(filter);
			if (built.error) { Mt5700.error(built.error); return; }
			// 先探数据面：激活时弹窗警告「扫描期间短暂断网、结束后自动恢复」，
			// 用户确认后才真正开扫。后端服务会自动断开/恢复数据面，无需用户手动操作。
			Mt5700d.client.sendCommand('AT^NDISSTATQRY?').then(function (res) {
				if (ndisDataActive(res)) {
					Mt5700.confirm('全网扫频需要短暂断开蜂窝数据连接（仅扫描期间，结束后自动恢复），期间无法上网。是否继续？', function () {
						doStart(built.command);
					}, '确认开始扫频');
				} else {
					doStart(built.command);
				}
			}).catch(function () {
				// 查询失败（模组忙/超时）不阻塞扫频，直接开扫；后端仍会按需断开并恢复。
				doStart(built.command);
			});
		}

		function doStart(command) {
			cells = [];
			note = '';
			scanning = true;
			startedRef = true;
			startBtn.style.display = 'none';
			cancelBtn.style.display = '';
			render();
			Mt5700.info('扫描中，全频段扫描可能需要几分钟');
			Mt5700d.client.sendCommand(command).then(function (res) {
				if (!res.success) throw new Error(res.error || '模组拒绝了扫频命令');
				note = '扫描中，全频段扫描可能需要几分钟';
				renderNote();
			}).catch(function (err) {
				scanning = false;
				startedRef = false;
				startBtn.style.display = '';
				cancelBtn.style.display = 'none';
				Mt5700.error((err && err.message) || '启动扫频失败');
				render();
			});
		}

		function cancel() {
			// 提示要在等应答之前给：模组收尾很快，结束推送常常比命令应答先到
			note = '已下发取消，等待模组收尾';
			renderNote();
			Mt5700d.client.sendCommand(Parse.SCAN_ABORT_COMMAND).then(function (res) {
				if (!res.success) throw new Error(res.error || '取消失败');
			}).catch(function (err) {
				Mt5700.error((err && err.message) || '取消扫频失败');
			});
		}

		function lockCell(cell) {
			var kind = cell.ratName === 'LTE' ? 'lte' : 'nr';
			var scs = cell.scs != null ? cell.scs : Parse.getDefaultScsType(cell.band);
			/* 锁小区(type=2)保留硬锁 0，但统一走后端原子事务：
			 * 10s CFUN 预算 + 1.1s 间隔 + 回读确认 + 失败强制回滚射频。 */
			var params = {
				kind: kind,
				type: 2,
				mobility: 0,
				bands: String(cell.band),
				arfcns: String(cell.freq),
				scs_types: kind === 'nr' ? String(scs) : '',
				pcis: String(cell.pci),
				toggle_airplane: true
			};
			Mt5700.confirm('确定锁定 ' + cell.ratName + ' Band ' + cell.band
				+ '（频点 ' + cell.freq + '，PCI ' + cell.pci + '）？', function () {
				Mt5700.info('正在锁定 ' + cell.ratName + ' PCI ' + cell.pci + '（后端原子事务）…');
				Mt5700d.client.lockFreq(params).then(function (res) {
					if (!res || !res.success) {
						var detail = (res && (res.failedDetail || res.error)) || '锁定失败';
						var at = res && res.failedAt ? '（失败步骤：' + res.failedAt + '）' : '';
						var radio = res && res.radioRecovered === false
							? '；射频未确认恢复，请检查 AT+CFUN? 或手动执行 AT+CFUN=1'
							: '';
						Mt5700.error('锁定失败：' + detail + at + radio);
					} else {
						Mt5700.success('已锁定 ' + cell.ratName + ' PCI ' + cell.pci);
					}
				}).catch(function (err) {
					Mt5700.error((err && err.message) || '锁定失败');
				});
			}, '确认锁定');
		}

		/* ---------- cellscan 推送订阅 ---------- */
		var handler = function (resp) {
			if (!resp || resp.type !== 'cellscan') return;
			var push = resp.data;
			if (!push) return;

			if (push.state === 'running') {
				var cell = push.cell ? Parse.parseScanLine(push.cell) : null;
				if (cell) { cells.push(cell); render(); }
				return;
			}

			scanning = false;
			startedRef = false;
			startBtn.style.display = '';
			cancelBtn.style.display = 'none';
			// 结束推送带完整结果，用它覆盖，避免中途丢包导致列表和 count 对不上
			if (push.lines) cells = Parse.parseScanLines(push.lines);

			if (push.state === 'error') {
				note = '';
				render();
				Mt5700.error('扫频失败：' + (push.error || '未知错误'));
				return;
			}
			note = push.state === 'aborted'
				? '已取消，保留已扫到的 ' + push.count + ' 个小区'
				: '扫描完成，共 ' + push.count + ' 个小区';
			render();
		};
		Mt5700d.client.subscribe(handler);

		/* ---------- 页面恢复 + 轮询核对 ---------- */
		function checkState() {
			Mt5700d.client.sendCommand(Parse.SCAN_STATE_COMMAND).then(function (res) {
				if (res.success && Parse.isScanRunning(String(res.data || ''))) {
					scanning = true;
					startBtn.style.display = 'none';
					cancelBtn.style.display = '';
					note = '检测到后台仍在扫描，可取消或等待结果';
					render();
				}
			});
		}

		var pollTimer = Ui.interval(2000, function () {
			if (!scanning) return;
			Mt5700d.client.sendCommand(Parse.SCAN_STATE_COMMAND).then(function (res) {
				if (res.success && !Parse.isScanRunning(String(res.data || ''))) {
					scanning = false;
					startedRef = false;
					startBtn.style.display = '';
					cancelBtn.style.display = 'none';
					note = '扫描已结束';
					render();
				}
			});
		});

		/* 离开本页（hash 路由切换）时停轮询、退订推送并主动收掉本页发起的扫频。
		 * LuCI view 无 dispose 钩子，原先的 _dispose 从不执行，扫频会一直空转 */
		Ui.onLeave(function () {
			clearInterval(pollTimer);
			Mt5700d.client.unsubscribe(handler);
			// 离开页面时主动收掉本页发起的扫频
			if (startedRef) Mt5700d.client.sendCommand(Parse.SCAN_ABORT_COMMAND).catch(function () {});
		});

		/* ---------- 初始化 ---------- */
		render();

		Ui.startup(body, function () {
			checkState();
		});

		return page;
	}
});
