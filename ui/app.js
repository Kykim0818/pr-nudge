// 대시보드 화면. 상태 계산은 전부 Rust 쪽에서 하고, 여기서는 받은 값을 그리기만 한다.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const GROUPS = [
  '내 리뷰가 필요함',
  '내 PR',
  '리뷰어를 기다리는 중',
  '작성자가 조치할 차례',
  '머지 가능',
  'Draft',
];

const rows = document.getElementById('rows');
const summary = document.getElementById('summary');
const footer = document.getElementById('footer');
const empty = document.getElementById('empty');
const onlyMine = document.getElementById('only-mine');

function cell(text, title) {
  const td = document.createElement('td');
  td.textContent = text;
  if (title) td.title = title;
  return td;
}

function render(snap) {
  summary.textContent = snap.updated
    ? `${snap.login} · 저장소 ${snap.repoCount}개 · 열린 PR ${snap.prCount}건 · 내 리뷰 대기 ${snap.needsMeCount}건 · ${snap.updated} 갱신`
    : '불러오는 중…';

  const prs = onlyMine.checked ? snap.prs.filter((p) => p.involved) : snap.prs;
  rows.replaceChildren();
  let group = -1;
  for (const pr of prs) {
    if (pr.group !== group) {
      group = pr.group;
      const tr = document.createElement('tr');
      tr.className = 'group';
      const td = cell(GROUPS[group]);
      td.colSpan = 7;
      tr.append(td);
      rows.append(tr);
    }

    const tr = document.createElement('tr');
    tr.className = 'pr'
      + (pr.needsMe ? ' needs-me' : '')
      + (pr.needsMe ? '' : pr.stale ? ' stale' : pr.problem ? ' problem' : '');
    tr.append(
      cell(pr.repo, pr.repo),
      cell(String(pr.number)),
      cell(pr.title, pr.title),
      cell(pr.author + (pr.mine ? ' (나)' : '')),
      cell(pr.status + (pr.snoozed ? ' · 오늘 알림 끔' : ''), pr.status),
      cell(pr.updated),
    );

    const act = document.createElement('td');
    act.className = 'act';
    if (pr.needsMe && !pr.snoozed) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.textContent = '오늘은 그만';
      btn.title = '이 PR의 알림을 내일까지 끕니다';
      btn.addEventListener('click', async (e) => {
        e.stopPropagation();
        await invoke('snooze', { key: pr.key });
        load();
      });
      act.append(btn);
    }
    tr.append(act);
    tr.addEventListener('dblclick', () => invoke('open_pr', { url: pr.url }));
    rows.append(tr);
  }
  empty.hidden = prs.length > 0;

  if (snap.errors.length > 0) {
    footer.className = 'error';
    footer.textContent = snap.errors.join('\n');
  } else {
    footer.className = '';
    footer.textContent = snap.load.length > 0
      ? '리뷰 대기 현황: ' + snap.load.map((l) => `${l.name} ${l.count}건`).join(' · ')
      : '리뷰 대기 현황: 대기 중인 리뷰 요청 없음';
  }
}

async function load() {
  render(await invoke('get_snapshot'));
}

document.getElementById('refresh').addEventListener('click', () => {
  summary.textContent = '갱신 중…';
  invoke('refresh');
});
onlyMine.addEventListener('change', load);
document.addEventListener('contextmenu', (e) => e.preventDefault());
listen('snapshot-updated', load);
load();
