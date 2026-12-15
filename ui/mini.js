// 항상 위에 떠 있는 작은 창. 접혀 있을 때는 내 상태를 한 줄로, 펼치면 내가 볼 PR을 보여준다.
// invoke, listen, $, el, prRow는 common.js에 있다.

const BAR_HEIGHT = 60;
let expanded = false;
let snap = null;

/** 접힌 막대: 동그라미의 숫자와 색이 지금 내 상태다. */
function renderBar() {
  const ring = $('ring');
  if (snap.needsLogin) {
    ring.className = 'off';
    ring.textContent = '!';
    $('headline').textContent = '로그인 필요';
    $('sub').textContent = '눌러서 대시보드 열기';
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
  ring.textContent = waiting.length === 0 ? '✓' : String(waiting.length);

  const mine = [];
  if (snap.myActionCount > 0) mine.push(`내 조치 필요 ${snap.myActionCount}`);
  if (snap.myReadyCount > 0) mine.push(`머지 가능 ${snap.myReadyCount}`);

  if (waiting.length === 0) {
    $('headline').textContent = '밀린 리뷰 없음';
    $('sub').textContent = mine.join(' · ') || `${snap.updated} 확인`;
  } else {
    $('headline').textContent = `내 리뷰를 기다리는 PR ${waiting.length}건`;
    // 목록은 오래 기다린 순서라 첫 번째가 가장 오래된 요청이다
    const detail = [reRequested > 0 ? `재요청 ${reRequested}건` : `가장 오래된 요청 ${waiting[0].age} 전`];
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
    detail.append(head);
    for (const pr of prs) detail.append(prRow(pr, { compact: true, onChange: load }));
  }
  if (total === 0) detail.append(el('div', 'none', snap.needsLogin ? '로그인이 필요합니다.' : '지금 볼 PR이 없습니다.'));

  const more = el('button', 'more', '대시보드에서 전체 보기');
  more.type = 'button';
  more.addEventListener('click', () => invoke('open_dashboard'));
  detail.append(more);
}

/** 내용에 맞춰 창 높이를 바꾼다. 화면 아래쪽에 있으면 위로 펼쳐진다. */
async function fit() {
  const wrap = $('wrap');
  wrap.classList.toggle('open', expanded);
  $('detail').hidden = !expanded;
  const height = expanded ? BAR_HEIGHT + $('detail').scrollHeight + 1 : BAR_HEIGHT;
  const direction = await invoke('mini_resize', { height });
  wrap.classList.toggle('up', expanded && direction === 'up');
}

async function load() {
  snap = await invoke('get_snapshot');
  renderBar();
  if (expanded) {
    renderDetail();
    await fit();
  }
}

async function toggle() {
  if (snap?.needsLogin) {
    invoke('open_dashboard');
    return;
  }
  expanded = !expanded;
  if (expanded) renderDetail();
  await fit();
}

$('ring').addEventListener('click', toggle);
$('toggle').addEventListener('click', toggle);
$('unpin').addEventListener('click', () => invoke('set_pin', { pinned: false }));

listen('snapshot-updated', load);
load();
