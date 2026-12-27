'use strict';

// 所有数据均为虚构，数值仅用来核对软件行为。
const test = require('node:test');
const assert = require('node:assert/strict');
const JSZip = require('jszip');
const T = require('../web/engine.js');
const IO = require('../web/io.js');

function record(table, values, number = '1') {
  const row = Object.fromEntries(T.fields[table].map(key => [key, values[key] ?? '']));
  return { ...row, 记录号: number };
}

function project() {
  const p = T.newProject('示例', 'installed', 'observed');
  p.db = {
    id: 'example', name: '虚构材料表', tracing: [],
    grades: [record('grades', {
      管道等级: 'GX', 管子名称: '示例管', 管子材料: '甲材', 管子标准号: '管标甲', 管子壁厚表: '管表甲',
      弯头名称: '示例弯头', 弯头代号: '45°', 弯头材料: '乙材', 弯头标准号: '弯标甲',
      法兰名称: '示例法兰', 法兰类型: 'WN', 法兰系列号: 'A', PN: 'PN16', 法兰面: 'RF',
      法兰材料: '丙材', 法兰标准号: '法标甲', 螺栓螺母表: '配套甲',
      垫片名称: '示例垫片', 垫片材料: '丁材', 垫片标准号: '垫标甲',
    })],
    pipes: [
      record('pipes', { 表名: '管表甲', DN: '40', 壁厚: 'Φ48×3' }),
      record('pipes', { 表名: '管表甲', DN: '60', 壁厚: 'Φ68×4' }, '2'),
    ],
    bolts: [record('bolts', {
      表名: '配套甲', DN: '40',
      螺栓名称: '示例螺柱', 螺栓规格: 'M8×40', 螺栓数量: '4', 螺栓材料: '戊材', 螺栓等级: '甲级', 螺栓标准: '栓标甲',
      螺母名称: '示例螺母', 螺母规格: 'M8', 螺母数量: '8', 螺母材料: '己材', 螺母等级: '乙级', 螺母标准: '母标甲',
    })],
    gaskets: [record('gaskets', { 表名: '示例垫片', DN: '40', 厚度: '2' })],
  };
  p.valves = [record('valves', {
    物料代号: 'QZ', 管道等级: 'GX', 阀门名称: '示例阀', 阀门型号: '阀甲', 材料: '庚材', 标准号: '阀标甲',
  })];
  return p;
}

function line(p, seq, amounts, ins = 'H') {
  const [l] = T.insert(p, T.preview(p, `QZ-${seq}-40-GX-${ins},甲端,乙端`));
  for (const it of l.items) it.qty = amounts[it.cat] ?? '0';
  return l;
}

function one(rows, cat) {
  const found = rows.filter(x => x.cat === cat);
  assert.equal(found.length, 1, cat + ' 应恰有一行');
  return found[0];
}

function column(sheet, name) {
  const i = sheet.header.indexOf(name);
  assert.notEqual(i, -1, '缺列 ' + name);
  return sheet.rows.map(row => row[i]);
}

function refresh(p, cat) {
  const result = T.auxRows(p, cat);
  assert.deepEqual(result.missing, []);
  T.refreshAux(p, cat, result);
  return result;
}

test('管号按字段去重，批内、已有、未知等级和无效口径分别处理', () => {
  const p = project();
  line(p, '01', {});
  const rows = T.preview(p, 'qz-01-DN040-gx-h\nQZ-02-40-GX\nQZ-02-040-GX\nQZ-03-40-GY\nQZ-04-0-GX');
  assert.deepEqual(rows.map(x => x.state), ['duplicate', 'ok', 'duplicate', 'unknown', 'invalid']);
  assert.deepEqual(T.insert(p, rows).map(x => x.tag), ['QZ-02-40-GX', 'QZ-03-40-GY']);
  assert.equal(T.insert(p, rows).length, 0);
});

test('CSV 允许乱序字段和引号，批内主键重复时不留部分更新', () => {
  const p = project();
  const csv = IO.csv({ header: ['壁厚', 'DN', '表名'], rows: [
    ['Φ48×3', '40', '管表甲'], ['Φ55×2', '50', '表,"乙"'], ['Φ48×3', '40', ' 管表甲 '],
  ] });
  const rows = IO.parseLibrary('示例.csv', Buffer.from(csv), 'pipes');
  assert.equal(rows[1].表名, '表,"乙"');
  const before = T.copy(p.db.pipes);
  assert.throws(() => T.mergeTable(p, 'pipes', rows), /重复/);
  assert.deepEqual(p.db.pipes, before);
  assert.deepEqual(T.mergeTable(p, 'pipes', rows.slice(0, 2)), { updated: 1, added: 1 });
});

test('空量、明确零、非法件数与有效长度在底稿及导出中各归其位', () => {
  const p = project();
  const l = line(p, '01', { AGZ: '1.125', BFM: '', CWT: '1.5', FFL: '0' });
  const r = T.build(p);
  assert.deepEqual(Object.fromEntries(r.draft.map(x => [x.cat, x.status])),
    { AGZ: 'ok', BFM: 'blank', CWT: 'held', FFL: 'zero' });
  assert.equal(one(r.held, 'CWT').qty, '1.5');
  assert.deepEqual(r.totals.map(x => x.qty), [1.125]);
  assert.deepEqual(column(IO.materialSheet(p, r, 'parts'), '管段编号'), [l.tag]);
  assert.deepEqual(column(IO.materialSheet(p, r, 'parts'), '数量'), [1.125]);
  assert.deepEqual(r.issues.map(x => x.code).sort(), ['MISSING_QTY', 'QUANTITY']);
});

test('同一 DN 有多种壁厚时须指定，等效写法能匹配，另一 DN 的规格不能借用', () => {
  const p = project();
  const it = one(line(p, '01', { AGZ: '2' }).items, 'AGZ');
  T.mergeTable(p, 'pipes', [{ 表名: '管表甲', DN: '40', 壁厚: 'Φ48×5' }]);
  const uncertain = T.build(p);
  assert.ok(uncertain.issues.some(x => x.code === 'PIPE_CHOICE'));
  assert.equal(uncertain.totals.length, 0);
  it.spec = 'Ø48.0*5.0';
  assert.equal(one(T.build(p).usable, 'AGZ').spec, 'Φ48×5');
  it.spec = '%%C68X4';
  const conflict = T.build(p);
  assert.ok(conflict.issues.some(x => x.code === 'PIPE_SPEC_DN'));
  assert.equal(one(conflict.held, 'AGZ').id, it.id);
  assert.equal(conflict.totals.length, 0);
});

test('同一法兰行衍生的垫片、螺柱和螺母分别可反查，手填副数优先', () => {
  const p = project();
  const l = line(p, '01', { FFL: '5' });
  const flange = one(l.items, 'FFL');
  flange.joints = '2';
  const r = T.build(p);
  assert.equal(r.fits[0].auto, false);
  assert.deepEqual(Object.fromEntries(r.totals.map(x => [x.cat, x.qty])), { FFL: 5, GSK: 2, BLT: 8, NUT: 16 });
  for (const total of r.totals) {
    const source = one(total.sources, total.cat);
    assert.equal(source.id, flange.id);
    assert.equal(source.lineId, l.id);
    assert.equal(source.qty, total.qty);
    assert.equal(r.sourceTotals.get(flange.id + ':' + total.cat), total);
  }
  p.hideDetailedBolts = true;
  const hidden = T.build(p);
  assert.deepEqual(IO.orderedDetails(p, hidden).map(x => x.cat), ['FFL', 'GSK']);
  assert.deepEqual(hidden.totals, r.totals);
});

test('按法兰数试算、明确不配、手填模式缺副数的处理不同', () => {
  const p = project();
  const flange = one(line(p, '01', { FFL: '3' }).items, 'FFL');
  const auto = T.build(p);
  assert.equal(one(auto.totals, 'BLT').qty, 12);
  assert.ok(auto.issues.some(x => x.code === 'FIT_ASSUMPTION'));
  flange.joints = '0';
  const none = T.build(p);
  assert.deepEqual(none.totals.map(x => x.cat), ['FFL']);
  assert.ok(none.issues.some(x => x.code === 'NO_FIT'));
  p.takeoff = 'explicit';
  flange.joints = '';
  const incomplete = T.build(p);
  assert.deepEqual(incomplete.totals.map(x => x.cat), ['FFL']);
  assert.ok(incomplete.issues.some(x => x.code === 'JOINTS'));
});

for (const [spec, issue] of [['WN60A,PN16,RF', 'SPEC_DN'], ['WN40A,PN25,RF', 'SPEC_PN'], ['WN40-PN25 RF', 'SPEC_PN']]) {
  test('手工确认也不放行有明确冲突的法兰 ' + spec, () => {
    const p = project();
    const l = line(p, '01', { FFL: '2' });
    const it = one(l.items, 'FFL');
    it.spec = spec;
    it.fitChecked = true;
    it.checkedKey = T.fitKey(l, it, p.db.grades[0]);
    const r = T.build(p);
    assert.deepEqual(r.totals.map(x => x.cat), []);
    assert.equal(one(r.held, 'FFL').id, it.id);
    assert.ok(r.issues.some(x => x.code === issue));
  });
}

test('先汇总再乘系数，连续量半入、计件向上取整，未应用草稿不改变结果', () => {
  const p = project();
  line(p, '01', { AGZ: '0.1', BFM: '1' });
  line(p, '02', { AGZ: '0.2', BFM: '2' });
  const key = one(T.build(p).totals, 'AGZ').factorKey;
  p.factors = { AGZ: '1.100', BFM: '1.005', [key]: '1.005' };
  p.factorDraft = { [key]: '1.060' };
  const r = T.build(T.restore(T.projectText(p)));
  const pipe = one(r.totals, 'AGZ');
  assert.deepEqual([pipe.qty, pipe.factor, pipe.adjusted], [0.3, 1.005, 0.302]);
  assert.deepEqual(pipe.sources.map(x => x.qty), [0.1, 0.2]);
  assert.equal(one(r.totals, 'BFM').adjusted, 4);
  assert.ok(r.issues.some(x => x.code === 'FACTOR_PENDING'));
});

test('正式表调量只在底稿数量未变时生效，失效后按新底稿汇总', () => {
  const p = project();
  const it = one(line(p, '01', { AGZ: '3' }).items, 'AGZ');
  T.editFormal(p, one(T.build(p).usable, 'AGZ'), { qty: '7' });
  assert.equal(one(T.build(p).totals, 'AGZ').qty, 7);
  assert.equal(it.qty, '3');
  it.qty = '4';
  const r = T.build(p);
  assert.equal(one(r.totals, 'AGZ').qty, 4);
  assert.ok(r.issues.some(x => x.id === it.id && x.code === 'FORMAL_STALE'));
});

test('总表人工减量必须提示配套不足，系数改变后停用旧调整', () => {
  const p = project();
  line(p, '01', { FFL: '2' });
  const bolt = one(T.build(p).totals, 'BLT');
  p.adjust = { [bolt.key]: { base: bolt.qty, factor: bolt.factor, adjusted: '7' } };
  const reduced = T.build(p);
  assert.equal(one(reduced.totals, 'BLT').adjusted, 7);
  assert.equal(reduced.fits[0].bolt, 8);
  assert.ok(reduced.issues.some(x => x.code === 'FASTENER_TOTAL'));
  p.factors[bolt.factorKey] = '1.05';
  const r = T.build(p);
  assert.equal(one(r.totals, 'BLT').adjusted, 9);
  assert.ok(r.issues.some(x => x.code === 'STALE_TOTAL'));
});

test('同规格不同等级默认分开，切换显示字段分组后仍能追溯两条来源', () => {
  const p = project();
  p.db.grades.push({ ...p.db.grades[0], 管道等级: 'GY', 记录号: '2' });
  const a = line(p, '01', { AGZ: '2' });
  const b = line(p, '02', { AGZ: '3' });
  one(b.items, 'AGZ').grade = 'GY';
  const strict = T.build(p);
  assert.deepEqual(strict.totals.map(x => [x.grade, x.qty]), [['GX', 2], ['GY', 3]]);
  p.grouping = 'visible';
  const merged = T.build(p);
  const total = one(merged.totals, 'AGZ');
  assert.equal(total.qty, 5);
  assert.deepEqual(total.sources.map(x => [x.lineId, x.grade, x.qty]), [[a.id, 'GX', 2], [b.id, 'GY', 3]]);
  assert.ok(merged.issues.some(x => x.code === 'MIXED_KEY'));
});

test('隐藏特性表不丢工况，管壳按长度、外护层按面积汇总', () => {
  const p = project();
  const l = line(p, '01', { AGZ: '5' });
  p.features = { [l.id]: { 工作温度: '27', 隔热材料: '示例管壳', 隔热厚度: '26' } };
  p.thermal = { pcover: '示例外护层' };
  p.disabledTags = [l.id];
  const { audit } = refresh(p, 'PINS');
  assert.equal(audit[0].temp, '27');
  // 外径 48 mm、两侧各 26 mm，外护层面积为 0.5π m²。
  assert.equal(Number(audit[0].area), 1.5708);
  const r = T.build(p);
  assert.deepEqual(r.features, []);
  assert.deepEqual(r.totals.map(x => [x.unit, x.qty]).sort(), [['m', 5], ['m', 5], ['m²', 1.5708]]);
  p.disabledTags = [];
  assert.deepEqual(T.build(p).stale, []);
});

test('管长变化暂停旧自动行和绝热出图，刷新只替换自动行', () => {
  const p = project();
  const pipe = one(line(p, '01', { AGZ: '2' }).items, 'AGZ');
  Object.assign(pipe, { thermal: '示例管壳', insThickness: '20' });
  p.extra.push({ id: T.uid(), cat: 'PINS', tag: '附加甲', name: '手填甲', qty: '3', unit: 'm' });
  const { rows } = refresh(p, 'PINS');
  pipe.qty = '4';
  const stale = T.build(p);
  assert.ok(stale.stale.includes('PINS'));
  assert.equal(one(stale.held, 'PINS').id, rows[0].id);
  assert.equal(one(stale.totals, 'PINS').name, '手填甲');
  assert.throws(() => IO.exchange(p, stale, 'GDGRCL'), /刷新/);
  refresh(p, 'PINS');
  const r = T.build(p);
  assert.deepEqual(r.stale, []);
  assert.deepEqual(r.usable.filter(x => x.cat === 'PINS').map(x => x.qty), [3, 4]);
  assert.deepEqual(column(IO.exchange(p, r, 'GDGRCL'), '管道长度').map(Number), [4]);
});

test('伴热未填温度时改变管壳选径，旧规格必须暂停汇总', () => {
  const p = project();
  const pipe = one(line(p, '01', { AGZ: '2' }).items, 'AGZ');
  Object.assign(pipe, { traced: true, thermal: '示例管壳', insThickness: '20' });
  p.db.tracing = [{ DN1: '40', DN2: '60' }];
  assert.equal(refresh(p, 'PINS').audit[0].shellDN, '60');
  p.db.tracing[0].DN2 = '80';
  assert.equal(T.auxRows(p, 'PINS').audit[0].shellDN, '80');
  const r = T.build(p);
  assert.ok(r.stale.includes('PINS'));
  assert.ok(!r.totals.some(x => x.cat === 'PINS'));
});

test('普通管道有温度但未伴热，改伴热对应表不应停用其绝热量', () => {
  const p = project();
  const l = line(p, '01', { AGZ: '2' });
  p.features = { [l.id]: { 工作温度: '27', 隔热材料: '示例管壳', 隔热厚度: '20' } };
  p.db.tracing = [{ DN1: '40', DN2: '60' }];
  refresh(p, 'PINS');
  p.db.tracing[0].DN2 = '80';
  const r = T.build(p);
  assert.deepEqual(r.stale, []);
  assert.equal(one(r.totals, 'PINS').qty, 2);
});

test('防腐按选段和每层克数计算，绝热段跳过面漆，换选段使旧结果失效', () => {
  const p = project();
  const insulated = line(p, '01', { AGZ: '10' });
  const bare = line(p, '02', { AGZ: '5' }, 'N');
  p.paint = {
    allPaint: false, lines: [insulated.id], rateUnit: 'g', skipInsulatedFinish: true,
    primer: '底漆甲', primerRate: '100', primerLayers: '2',
    finish: '面漆乙', finishRate: '100', finishLayers: '1',
  };
  const { rows } = refresh(p, 'COAT');
  // π × 0.048 m × 10 m × 100 g/m² × 2 层，折为 kg。
  assert.deepEqual(rows.map(x => [x.tag, x.name, Number(x.qty)]), [[insulated.tag, '底漆甲', 0.3016]]);
  p.paint.lines = [bare.id];
  assert.deepEqual(T.build(p).stale, ['COAT']);
  const next = refresh(p, 'COAT');
  assert.deepEqual(next.rows.map(x => [x.name, Number(x.qty)]), [['底漆甲', 0.1508], ['面漆乙', 0.0754]]);
  assert.deepEqual(T.build(p).stale, []);
});

function equipment(tag) {
  return {
    设备位号: tag, 保温代号: 'H', 直径: '1000', 直筒高度: '2000',
    台数: '3', 保温厚度: '30', 核定面积: '21.2345', 核定体积: '0.7',
  };
}

test('重复位号整组排除，独立设备的核定总量不再乘台数，保护面积零不回填', () => {
  const p = project();
  p.thermal = { ehot: '设备保温甲', ecover: '设备外护乙' };
  p.equipment = [equipment('EQ-A'), equipment(' eq-a '), { ...equipment('EQ-B'), 保护面积: '0' }];
  const result = T.auxRows(p, 'EINS');
  assert.deepEqual(result.rows.map(x => [x.tag, Number(x.qty)]), [['EQ-B', 21.2345]]);
  assert.equal(Number(result.audit[0].volume), 0.7);
  assert.ok(result.missing.some(x => x.includes('EQ-A')));
  T.refreshAux(p, 'EINS', result);
  const r = T.build(p);
  assert.equal(one(r.totals, 'EINS').adjusted, 21.2345);
  assert.ok(r.issues.some(x => x.code === 'EQUIPMENT_DUPLICATE' && x.tag === 'EQ-A'));
});

test('已有设备生成绝热行后再引入重复位号，旧量也须从汇总和复算表撤下', () => {
  const p = project();
  p.thermal = { ehot: '设备保温甲' };
  p.equipment = [equipment('EQ-A')];
  refresh(p, 'EINS');
  p.equipment.push(equipment('eq-a'));
  const r = T.build(p);
  assert.equal(r.totals.length, 0);
  assert.deepEqual(r.stale, ['EINS']);
  assert.equal(IO.schedules(p, r).find(s => s.name === '设备隔热复算').rows.length, 0);
  assert.throws(() => IO.exchange(p, r, 'SBGRCL'), /刷新/);
});

test('隐藏总表零量后，追溯序号与可见总表逐行对应，XLSX 保留数字和两条来源', async () => {
  const p = project();
  const a = line(p, '01', { AGZ: '4', BFM: '2' });
  const b = line(p, '02', { BFM: '3' });
  const pipe = one(T.build(p).totals, 'AGZ');
  p.hideZeros = true;
  p.adjust = { [pipe.key]: { base: pipe.qty, factor: pipe.factor, adjusted: '0' } };
  const sheets = IO.schedules(p, T.build(p));
  const total = sheets.find(s => s.name === IO.outputNames.total);
  const trace = sheets.find(s => s.name === '汇总追溯');
  assert.deepEqual(column(total, '计入量'), [5]);
  assert.deepEqual(column(total, '来源数'), [2]);
  assert.deepEqual(column(trace, '总表序号'), [1, 1]);
  assert.deepEqual(column(trace, '管段或设备编号'), [a.tag, b.tag]);
  assert.deepEqual(column(trace, '来源数量'), [2, 3]);
  const zip = await JSZip.loadAsync(await IO.xlsx([total, trace]));
  const first = await zip.file('xl/worksheets/sheet1.xml').async('string');
  const second = await zip.file('xl/worksheets/sheet2.xml').async('string');
  assert.match(first, /<v>5<\/v>/);
  assert.ok(second.includes(a.tag) && second.includes(b.tag));
  assert.ok(!second.includes('示例管'));
});

test('恢复工程时手工补项不能复用底稿行标识，否则两项无法分别反查', () => {
  const p = project();
  const l = line(p, '01', { AGZ: '4' });
  const pipe = one(l.items, 'AGZ');
  p.manual = [{ id: pipe.id, cat: 'AGZ', lineId: l.id, name: '补管甲', spec: 'Φ48×3', qty: '2', unit: 'm' }];
  assert.throws(() => T.restore(T.projectText(p)), /重复/);
});

// 直接构造工程交换格式中的历史索引，不读取任何外部工程或表格。
function history() {
  const p = project();
  const l = line(p, '01', { AGZ: '3' });
  const pipe = one(l.items, 'AGZ');
  Object.assign(pipe, { sourceRow: 11, sourceStage: 'formal' });
  const common = {
    cat: 'AGZ', name: '示例管', spec: 'Φ48×3', material: '甲材', remark: '管标甲', unit: 'm', qty: '3',
  };
  const formal = { ...common, row: 11, tag: l.tag, grade: l.grade, dn: l.dn };
  p.legacy = {
    version: 1, stage: 'formal', title: '虚构索引', profiles: {}, warnings: [], features: [],
    stages: { draft: [{ ...formal, row: 7, qty: '2' }], formal: [formal] },
    oldTotal: [{ ...common, row: 21 }],
  };
  return { p, l, pipe };
}

test('历史阶段只作对照，按当前明细原量核对旧总表，保留行号和底稿差异', () => {
  const { p, l } = history();
  p.factors.AGZ = '1.1';
  const r = T.build(T.restore(T.projectText(p)));
  assert.equal(one(r.totals, 'AGZ').adjusted, 3.3);
  assert.equal(r.archive.sameTotals, 1);
  assert.equal(r.archive.totals[0].now, 3);
  assert.equal(r.archive.baseChanges.length, 1);
  const trace = one(r.archive.trace.get(l.tag), 'AGZ');
  assert.deepEqual([trace.draft, trace.formal, trace.now], ['2', '3', '3']);
  assert.match(trace.rows, /7\s*\/\s*11/);
  const old = IO.schedules(p, r).find(s => s.name === '历史总表比对');
  assert.deepEqual(column(old, '旧总表行'), [21]);
});

test('旧总表同一物料重复两行各 3 m，当前只有 3 m，不能两行都判为相符', () => {
  const { p } = history();
  p.legacy.oldTotal.push({ ...p.legacy.oldTotal[0], row: 22 });
  const r = T.build(p);
  assert.equal(one(r.totals, 'AGZ').qty, 3);
  assert.deepEqual(r.archive.totals.map(x => x.row), [21, 22]);
  assert.ok(r.archive.sameTotals < 2, '一份现量不能重复核销两条历史行');
});

test('历史正式行从空白改成零，仍能由原行号识别，且不产生正量', () => {
  const { p, l, pipe } = history();
  p.legacy.stages.formal[0].qty = '';
  pipe.qty = '0';
  const r = T.build(p);
  assert.equal(r.totals.length, 0);
  const trace = one(r.archive.trace.get(l.tag), 'AGZ');
  assert.match(trace.flag, /空白.*零/);
  assert.equal(one(r.draft, 'AGZ').source, 11);
});

test('分表按实际用量，总表按计入量，待补行不出图且备注不破坏交换列位', () => {
  const p = project();
  const l = line(p, '01', { AGZ: '2.5', BFM: '1.5' });
  Object.assign(one(l.items, 'AGZ'), { weight: '2', note: '甲;乙!\n丙' });
  p.factors.AGZ = '1.1';
  const r = T.build(p);
  assert.equal(one(r.held, 'BFM').qty, '1.5');
  for (const [kind, amount, weight] of [['FCL', 2.5, 5], ['ZCL', 2.75, 5.5]]) {
    const sheet = IO.exchange(p, r, kind);
    const items = { ...sheet, rows: sheet.rows.filter(row => row[0] === '') };
    assert.deepEqual(column(items, '名称'), ['示例管']);
    assert.deepEqual(column(items, '数量'), [amount]);
    assert.deepEqual(column(items, '总重'), [weight]);
    const text = IO.legacyText(sheet).trimEnd();
    const lines = text.split(/\r?\n/);
    assert.equal(lines.length, sheet.rows.length);
    assert.ok(lines.every(row => row.split(';').length === sheet.header.length));
    assert.match(text, /%%C48X3/);
    assert.ok(!text.includes('!'));
  }
});
