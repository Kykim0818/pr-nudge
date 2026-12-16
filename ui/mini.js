// 막대 모드. 접혀 있을 때는 내 상태를 한 줄로, 펼치면 내가 볼 PR을 보여준다.
// invoke, listen, $, el, prRow는 common.js에 있다.

const BAR_HEIGHT = 82; // 막대 56 + 상태 줄 26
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
  // 상태 줄: 알림을 껐는지와, PR 목록을 마지막으로 전체 조회한 시각
  const muted = !!snap.muteLabel;
  $('mute').className = muted ? 'on' : '';
  $('mute').innerHTML = muted ? BELL_OFF : BELL;
  if (muted) $('mute').append(el('span', '', snap.muteLabel));
  $('mute').title = muted ? '알림 다시 켜기' : '1시간 동안 알림 끄기';
  $('checked').textContent = snap.updated ? `${snap.updated} 확인` : '';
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
  ring.className = todo.length === 0 ? 'off' : 'todo';
  if (todo.length === 0) ring.innerHTML = CHECK;
  else ring.textContent = String(todo.length);

  // 첫째 줄: 내가 움직여야 하는 것만 굵게, 기다리는 것은 옆에 흐리게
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
  const all = [...reasons].sort((x, y) => y[1] - x[1]).map(([name, n]) => `${name} ${n}`);
  // 막대가 좁아서 많은 이유 둘만 쓰고 나머지는 합친다. 전체는 마우스를 올리면 보인다.
  const rest = todo.length - [...reasons.values()].sort((x, y) => y - x).slice(0, 2).reduce((a, n) => a + n, 0);
  const parts = [all.slice(0, 2).join(' · ') + (rest > 0 ? ` 외 ${rest}` : '')];
  if (snap.oldestTodo) parts.push(`가장 오래 ${snap.oldestTodo}`);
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

  // 알림 잠시 끄기. 접힌 막대의 종은 1시간만, 여기서는 길이를 고른다.
  const muteRow = el('div', 'mute-row' + (snap.muteLabel ? ' on' : ''));
  muteRow.append(el('span', '', snap.muteLabel || '알림 잠시 끄기'));
  const choices = snap.muteLabel ? [['다시 켜기', () => invoke('unmute')]] : [
    ['1시간', () => invoke('mute', { minutes: 60 })],
    ['2시간', () => invoke('mute', { minutes: 120 })],
    ['오늘', () => invoke('mute', {})],
  ];
  for (const [label, run] of choices) {
    const button = el('button', '', label);
    button.type = 'button';
    button.addEventListener('click', async () => { await run(); load(); });
    muteRow.append(button);
  }
  detail.append(muteRow);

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
    full = BAR_HEIGHT + $('detail').scrollHeight;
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
$('mute').addEventListener('click', async () => {
  if (!snap) return;
  await (snap.muteLabel ? invoke('unmute') : invoke('mute', { minutes: 60 }));
  load();
});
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
