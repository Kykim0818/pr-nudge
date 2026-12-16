// 막대 모드. 접혀 있을 때는 내 상태를 한 줄로, 펼치면 내가 볼 PR을 보여준다.
// invoke, listen, $, el, prRow는 common.js에 있다.

const BAR_HEIGHT = 68; // 막대 56 + 손잡이 12
let expanded = false;
let snap = null;
// 글자 ✓는 가늘고 뾰족해서, 다른 아이콘과 같은 둥글고 굵은 선으로 그린다
const CHECK = '<svg viewBox="0 0 24 24"><path d="M5 12.500l4.500 4.500L19 7.500"/></svg>';
let up = false; // 화면 아래쪽에 있어서 위로 펼쳐지는지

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

/** 접힌 막대: 동그라미의 숫자와 색이 지금 내 상태다. */
function renderBar() {
  const ring = $('ring');
  $('on-top').checked = snap.onTop;
  setAttention(snap.attention);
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

  const waiting = snap.prs.filter((p) => p.needsMe);
  const reRequested = waiting.filter((p) => p.reRequested).length;
  const hot = waiting.some((p) => p.reRequested || p.stale);
  ring.className = waiting.length === 0 ? '' : hot ? 'hot' : 'warn';
  if (waiting.length === 0) ring.innerHTML = CHECK;
  else ring.textContent = String(waiting.length);

  const mine = [];
  if (snap.myActionCount > 0) mine.push(`내 조치 ${snap.myActionCount}`);
  if (snap.myReadyCount > 0) mine.push(`머지 ${snap.myReadyCount}`);

  if (waiting.length === 0) {
    $('headline').textContent = '밀린 리뷰 없음';
    $('sub').textContent = mine.join(' · ') || `${snap.updated} 확인`;
  } else {
    $('headline').textContent = `리뷰 대기 ${waiting.length}건`;
    // 목록은 오래 기다린 순서라 첫 번째가 가장 오래된 요청이다
    const detail = [reRequested > 0 ? `재요청 ${reRequested}` : `${waiting[0].age} 전부터`];
    $('sub').textContent = detail.concat(mine).join(' · ');
  }
}

/** 펼친 목록: 내 리뷰가 필요한 PR과, 내가 움직여야 하는 내 PR. */
function renderDetail() {
  const detail = $('detail');
  detail.replaceChildren();
  const sections = [
    ['내 리뷰가 필요함', snap.prs.filter((p) => p.needsMe)],
    ['내 PR', snap.prs.filter((p) => p.mine && !p.needsMe && p.turn !== 'draft')],
  ];
  let total = 0;
  for (const [title, prs] of sections) {
    if (prs.length === 0) continue;
    total += prs.length;
    const head = el('div', 'group-head', title);
    head.append(el('span', 'n', String(prs.length)));
    // PR 줄은 누르면 열리므로, 묶음 제목과 빈 곳을 잡고 창을 끌 수 있게 한다
    for (const node of [head, ...head.children]) node.setAttribute('data-tauri-drag-region', '');
    detail.append(head);
    for (const pr of prs) detail.append(prRow(pr, { compact: true, onChange: load }));
  }
  if (total === 0) detail.append(el('div', 'none', snap.needsLogin ? '로그인이 필요합니다.' : '지금 볼 PR이 없습니다.'));

  const more = el('div', 'more');
  const dashboard = el('button', '', '대시보드 모드로 전환');
  dashboard.type = 'button';
  dashboard.addEventListener('click', () => invoke('switch_mode', { mode: 'dashboard' }));
  const settings = el('button', '', '설정');
  settings.type = 'button';
  settings.addEventListener('click', () => invoke('open_settings'));
  more.append(dashboard, settings);
  detail.append(more);
}

/** 내용에 맞춰 창 높이를 바꾼다. 아래로 펼치고, 아래에 자리가 없을 때만 위로 펼친다. */
async function fit() {
  const wrap = $('wrap');
  wrap.classList.toggle('open', expanded);
  // 펼쳤을 때의 높이를 미리 잰다. 접혀 있어도 이 높이로 어느 쪽으로 펼쳐질지 정해 화살표에 보여준다.
  let full = BAR_HEIGHT;
  if (snap && !needsSetup()) {
    if (!expanded) renderDetail();
    $('detail').hidden = false;
    full = BAR_HEIGHT + $('detail').scrollHeight + 1;
  }
  $('detail').hidden = !expanded;
  const height = expanded ? full : BAR_HEIGHT;
  up = (await invoke('mini_resize', { height, expandedHeight: full })) === 'up';
  // 위로 펼쳐지는 자리에서는 접혀 있을 때도 손잡이가 막대 위쪽에 온다
  wrap.classList.toggle('up', up);
  // 화살표는 누르면 움직일 방향을 가리킨다: 접혀 있으면 펼쳐질 쪽, 펼쳐져 있으면 접힐 쪽
  $('toggle').classList.toggle('flip', up !== expanded);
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
$('toggle').addEventListener('click', toggle);
$('hide').addEventListener('click', () => invoke('hide_bar'));
$('to-dashboard').addEventListener('click', () => invoke('switch_mode', { mode: 'dashboard' }));
$('on-top').addEventListener('change', () => invoke('set_always_on_top', { onTop: $('on-top').checked }));
$('headline').parentElement.addEventListener('dblclick', toggle);
// 막대를 끌어 옮기면 펼쳐질 방향이 바뀔 수 있다
$('bar').addEventListener('mouseenter', () => { if (!expanded) fit(); });

$('wrap').addEventListener('mouseenter', acknowledge);
$('wrap').addEventListener('pointerdown', acknowledge);
listen('attention', (e) => setAttention(e.payload));
listen('on-top-changed', (e) => { $('on-top').checked = e.payload; });

listen('snapshot-updated', load);
load();
