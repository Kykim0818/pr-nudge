// 전체 보기와 막대가 함께 쓰는 것: PR 한 줄을 그리는 방법.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);

// 테마: 설정이 'system'이면 OS를 따르고, 'light'/'dark'면 그쪽으로 고정한다.
const systemDark = matchMedia('(prefers-color-scheme: dark)');
let themeChoice = 'system';
function applyTheme(choice) {
  if (choice) themeChoice = choice;
  const dark = themeChoice === 'dark' || (themeChoice !== 'light' && systemDark.matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}
applyTheme();
systemDark.addEventListener('change', () => applyTheme());
invoke('get_theme').then(applyTheme).catch(() => {});
listen('theme-changed', (e) => applyTheme(e.payload));

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const BELL = '<svg viewBox="0 0 24 24"><path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.410 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/></svg>';
const BELL_OFF = '<svg viewBox="0 0 24 24"><path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M17 17H4a1 1 0 0 1-.74-1.673C4.590 13.956 6 12.499 6 8a6 6 0 0 1 .258-1.742"/><path d="m2 2 20 20"/><path d="M8.668 3.010A6 6 0 0 1 18 8c0 2.687.770 4.653 1.707 6.050"/></svg>';

/** PR 상태를 나타내는 배지들. 가장 중요한 것 하나가 앞에 온다. */
function badgesFor(pr) {
  const list = [];
  const add = (text, tone, title) => list.push({ text, tone, title });
  switch (pr.turn) {
    case 'needsMe':
      if (pr.reRequested) add('재요청', 'red', '내가 리뷰한 뒤 다시 요청받았습니다');
      else if (pr.viaTeam) add('팀 요청', 'amber', '내가 속한 팀에 온 리뷰 요청입니다');
      else add('리뷰 필요', 'amber');
      if (pr.snoozed) add('오늘 알림 끔', '');
      break;
    case 'waiting':
      add('리뷰 대기', 'blue', pr.waitingOn.join(', '));
      break;
    case 'ready':
      add('머지 가능', 'green');
      break;
    case 'draft':
      add('Draft', '');
      break;
    default:
      add(pr.status.split(' · ')[0], pr.mine ? 'amber' : '', pr.status);
  }
  // 리뷰어를 기다리는 내 PR이라도 답하지 않은 댓글이 있으면 그것이 먼저다
  if (pr.todoReason === '댓글') list.unshift({ text: '새 댓글', tone: 'amber', title: '내가 마지막으로 움직인 뒤에 달린 댓글이 있습니다' });
  if (pr.ciFailed) add('CI 실패', 'red');
  if (pr.conflict) add('충돌', 'red');
  if (pr.stale && pr.turn !== 'needsMe') add('오래됨', 'plain', pr.status);
  return list;
}

function dotClass(pr) {
  if (pr.turn === 'needsMe') return pr.reRequested || pr.stale ? 'dot hot' : 'dot needsMe';
  if (pr.turn === 'ready') return 'dot ready';
  if (pr.turn === 'waiting') return 'dot waiting';
  return 'dot';
}

/**
 * PR 한 줄. 누르면 브라우저로 연다.
 * compact면 배지를 하나만 보여준다(작은 창용). onChange는 "오늘은 그만"을 누른 뒤 다시 그릴 때 부른다.
 */
function prRow(pr, { compact = false, onChange } = {}) {
  const row = el('div', 'pr' + (pr.needsMe ? ' needs-me' : '') + (!pr.todo && (pr.turn === 'draft' || pr.needsMe || (pr.stale && !pr.needsMe)) ? ' dim' : ''));
  row.title = `${pr.title}\n${pr.status}`;

  const body = el('div', 'body');
  body.append(el('div', 'title', pr.title));
  body.append(el('div', 'meta', compact ? `${pr.key} · ${pr.age}` : `${pr.key} · ${pr.author}${pr.mine ? ' (나)' : ''}`));

  const badges = el('div', 'badges');
  for (const b of compact ? badgesFor(pr).slice(0, 1) : badgesFor(pr)) {
    const badge = el('span', 'badge ' + b.tone, b.text);
    if (b.title) badge.title = b.title;
    badges.append(badge);
  }

  row.append(el('span', dotClass(pr)), body, badges);
  if (!compact) row.append(el('span', 'age', pr.age));

  if (pr.needsMe && !pr.snoozed) {
    const snooze = el('button', 'icon snooze');
    snooze.type = 'button';
    snooze.title = '오늘은 그만: 이 PR의 알림을 내일까지 끕니다';
    snooze.innerHTML = BELL_OFF;
    snooze.addEventListener('click', async (e) => {
      e.stopPropagation();
      await invoke('snooze', { key: pr.key });
      onChange?.();
    });
    row.append(snooze);
  } else if (!compact) {
    row.append(el('span', 'icon snooze'));
  }

  row.addEventListener('click', () => invoke('open_pr', { url: pr.url }));
  return row;
}

document.addEventListener('contextmenu', (e) => {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
});
