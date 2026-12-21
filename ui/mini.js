// 막대. 접혀 있을 때는 내 상태를 한 줄로, 펼치면 내가 볼 PR을 보여준다.
// invoke, listen, $, el, prRow는 common.js에 있다.

const BAR_HEIGHT = 82; // 막대 56 + 상태 줄 26
const MENU_HEIGHT = 40; // 알림 끄기 길이를 고르는 줄
const UPDATE_HEIGHT = 28; // 새 버전이 있을 때만 생기는 줄
// 새 버전을 설치하는 중인지와, 실패했으면 그 이유
let updating = false;
let updateError = '';
let expanded = false;
// 종을 눌러 알림 끄기 길이를 고르는 중인지
let menuOpen = false;
let snap = null;
// 글자 ✓는 가늘고 뾰족해서, 다른 아이콘과 같은 둥글고 굵은 선으로 그린다
const CHECK = '<svg viewBox="0 0 24 24"><path d="M5 12.500l4.500 4.500L19 7.500"/></svg>';

/** 로그인이 안 됐거나 저장소가 없어서 첫 설정이 필요한 상태인지. */
const needsSetup = () => snap.needsLogin || (snap.repoCount === 0 && (snap.updated || snap.errors.length > 0));

/** 새 소식이 오면 사용자가 볼 때까지 막대가 부드럽게 깜빡인다. */
function setAttention(on) {
  $('wrap').classList.toggle('attn', !!on);
}

/** 막대에 마우스를 올리거나 누르면 봤다고 본다. */
function acknowledge() {
  if (!$('wrap').classList.contains('attn')) return;
  setAttention(false);
  invoke('acknowledge');
}

/** 새 버전 줄: 있을 때만 보이고, 누르면 내려받아 설치한다. */
function renderUpdate() {
  const row = $('update-row');
  row.hidden = !snap.updateVersion;
  row.classList.toggle('busy', updating);
  row.classList.toggle('failed', !!updateError);
  row.title = updateError;
  $('update-text').textContent = updating ? '새 버전 내려받는 중…' : updateError ? '업데이트 실패 · 다시 시도' : `새 버전 ${snap.updateVersion} · 업데이트`;
}

/** 접힌 막대: 동그라미의 숫자와 색이 지금 내 상태다. */
function renderBar() {
  const ring = $('ring');
  updating = updating || snap.updateInstalling;
  renderUpdate();
  $('on-top').checked = snap.onTop;
  $('hide').title = snap.hideTo === 'taskbar' ? '최소화' : '트레이로 숨기기';
  setAttention(snap.attention);
  // 상태 줄: 알림을 껐는지와, PR 목록을 마지막으로 전체 조회한 시각
  const muted = !!snap.muteLabel;
  $('mute').className = muted ? 'on' : '';
  $('mute').innerHTML = muted ? BELL_OFF : BELL;
  if (muted) $('mute').append(el('span', '', snap.muteLabel));
  $('mute').title = muted ? '알림 다시 켜기' : '알림 잠시 끄기';
  if (muted) menuOpen = false;
  // 연습 모드에서는 가짜 PR을 진짜로 착각하지 않게 어떤 상황인지 늘 보여 준다
  const checked = snap.updated ? `${snap.updated} 확인` : '';
  $('checked').textContent = snap.practice ? `연습: ${snap.practice}${checked ? ' · ' + checked : ''}` : checked;
  if (needsSetup()) {
    ring.className = 'off';
    ring.textContent = '!';
    $('headline').textContent = snap.needsLogin ? '로그인 필요' : '저장소 없음';
    $('sub').textContent = snap.needsLogin ? '눌러서 로그인하기' : '눌러서 저장소 추가하기';
    return;
  }
  if (!snap.updated) {
    ring.className = 'off';
    ring.textContent = '·';
    $('headline').textContent = snap.errors.length > 0 ? '불러오지 못함' : '불러오는 중…';
    $('sub').textContent = '';
    return;
  }

  const todo = snap.prs.filter((p) => p.todo);
  // 확인할 것이 없으면 초록 체크. 회색은 설정 필요·불러오는 중에만 쓴다.
  ring.className = todo.length === 0 ? 'clear' : 'todo';
  if (todo.length === 0) ring.innerHTML = CHECK;
  else ring.textContent = String(todo.length);

  // 첫째 줄: 두 숫자를 항상 같은 자리에, 전부 굵게
  const head = $('headline');
  head.replaceChildren(el('span', todo.length === 0 ? 'none' : 'todo', `확인할 PR ${todo.length}`));
  head.append(el('span', 'wait', ` · 기다리는 PR ${snap.waitingCount}`));

  // 둘째 줄: 무엇 때문인지. PR 하나는 이유 하나로만 센다.
  if (todo.length === 0) {
    $('sub').textContent = snap.waitingCount > 0 ? '내 PR이 리뷰를 기다리는 중' : '걸린 PR 없음';
    $('sub').title = '';
    return;
  }
  const reasons = new Map();
  for (const p of todo) reasons.set(p.todoReason, (reasons.get(p.todoReason) || 0) + 1);
  // PR이 하나뿐이면 첫째 줄의 숫자와 겹치므로 이유만 쓴다
  const all = [...reasons].sort((x, y) => y[1] - x[1]).map(([name, n]) => (todo.length === 1 ? name : `${name} ${n}`));
  // 막대가 좁아서 많은 이유 둘만 쓰고 나머지는 합친다. 전체는 마우스를 올리면 보인다.
  const rest = todo.length - [...reasons.values()].sort((x, y) => y - x).slice(0, 2).reduce((a, n) => a + n, 0);
  const parts = [all.slice(0, 2).join(' · ') + (rest > 0 ? ` 외 ${rest}` : '')];
  // 내 차례가 된 지 얼마나 됐는지. 여럿이면 그중 가장 오래된 것.
  if (snap.oldestTodo) parts.push(snap.oldestTodo === '방금' ? '방금' : `${todo.length > 1 ? '최장 ' : ''}${snap.oldestTodo}째`);
  $('sub').textContent = parts.join(' · ');
  $('sub').title = all.join(' · ');
}

/** 펼친 목록: 내가 확인할 PR과, 리뷰어를 기다리는 내 PR. */
function renderDetail() {
  const detail = $('detail');
  detail.replaceChildren();
  const sections = [
    // 봇 알림을 꺼서 숫자에 안 들어간 봇 PR의 리뷰 요청도 흐리게 함께 보여준다
    ['확인할 PR', snap.prs.filter((p) => p.todo || p.needsMe)],
    ['기다리는 PR', snap.prs.filter((p) => p.waiting)],
  ];
  let total = 0;
  for (const [title, prs] of sections) {
    if (prs.length === 0) continue;
    total += prs.length;
    const head = el('div', 'group-head', title);
    head.append(el('span', 'n', String(prs.filter((p) => p.todo || p.waiting).length)));
    // PR 줄은 누르면 열리므로, 묶음 제목과 빈 곳을 잡고 창을 끌 수 있게 한다
    for (const node of [head, ...head.children]) node.setAttribute('data-tauri-drag-region', '');
    detail.append(head);
    for (const pr of prs) detail.append(prRow(pr, { compact: true, onChange: load }));
  }
  if (total === 0) detail.append(el('div', 'none', snap.needsLogin ? '로그인이 필요합니다.' : '확인할 PR도, 기다리는 PR도 없습니다.'));
}

/** 내용에 맞춰 창 높이를 바꾼다. 항상 아래로 펼치고, 화면 아래가 모자라면 목록 안에서 스크롤한다. */
async function fit() {
  $('wrap').classList.toggle('open', expanded);
  $('detail').hidden = !expanded;
  $('mute-menu').hidden = !menuOpen;
  $('mute').classList.toggle('picking', menuOpen);
  const base = BAR_HEIGHT + (menuOpen ? MENU_HEIGHT : 0) + ($('update-row').hidden ? 0 : UPDATE_HEIGHT);
  const height = expanded ? base + $('detail').scrollHeight : base;
  await invoke('mini_resize', { height });
  // 화살표는 누르면 움직일 방향을 가리킨다: 접혀 있으면 아래, 펼쳐져 있으면 위
  $('toggle').classList.toggle('flip', expanded);
  $('toggle').title = $('ring').title = expanded ? '접기' : '펼치기';
}

async function load() {
  snap = await invoke('get_snapshot');
  renderBar();
  if (expanded) renderDetail();
  await fit();
}

async function toggle() {
  if (!snap) return;
  if (needsSetup()) {
    invoke('open_setup');
    return;
  }
  expanded = !expanded;
  if (expanded) renderDetail();
  await fit();
}

$('ring').addEventListener('click', toggle);
// 종: 꺼져 있으면 바로 다시 켜고, 켜져 있으면 얼마나 끌지 고르는 줄을 여닫는다
$('mute').addEventListener('click', async () => {
  if (!snap) return;
  if (snap.muteLabel) {
    await invoke('unmute');
    load();
    return;
  }
  menuOpen = !menuOpen;
  fit();
});
$('mute-menu').addEventListener('click', async (e) => {
  const minutes = e.target.dataset?.minutes;
  if (minutes === undefined) return;
  menuOpen = false;
  await invoke('mute', minutes ? { minutes: Number(minutes) } : {});
  load();
});
// 고르지 않고 다른 곳으로 가면 줄을 닫는다
window.addEventListener('blur', () => { if (menuOpen) { menuOpen = false; fit(); } });
$('open-settings').addEventListener('click', () => invoke('open_settings'));
$('update-row').addEventListener('click', () => {
  if (updating) return;
  updating = true;
  updateError = '';
  renderUpdate();
  invoke('install_update');
});
listen('update-state', (e) => {
  updating = !!e.payload.installing;
  updateError = [e.payload.error, e.payload.detail].filter(Boolean).join('\n');
  if (snap) renderUpdate();
});
$('toggle').addEventListener('click', toggle);
$('hide').addEventListener('click', () => invoke('hide_bar'));
// 작업표시줄에서 다시 올라오면 그사이 바뀐 내용에 맞춰 창 높이를 다시 잡는다
document.addEventListener('visibilitychange', () => { if (!document.hidden) fit(); });
$('to-overview').addEventListener('click', () => invoke('open_overview'));
$('on-top').addEventListener('change', () => invoke('set_always_on_top', { onTop: $('on-top').checked }));
$('headline').parentElement.addEventListener('dblclick', toggle);

$('wrap').addEventListener('mouseenter', acknowledge);
$('wrap').addEventListener('pointerdown', acknowledge);
listen('attention', (e) => setAttention(e.payload));
listen('on-top-changed', (e) => { $('on-top').checked = e.payload; });

listen('snapshot-updated', load);
load();
