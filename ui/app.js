// 대시보드 화면. 상태 계산은 전부 Rust 쪽에서 하고, 여기서는 받은 값을 그리기만 한다.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);

// ---------------------------------------------------------------- PR 목록

const GROUPS = [
  '내 리뷰가 필요함',
  '내 PR',
  '리뷰어를 기다리는 중',
  '작성자가 조치할 차례',
  '머지 가능',
  'Draft',
];

function cell(text, title) {
  const td = document.createElement('td');
  td.textContent = text;
  if (title) td.title = title;
  return td;
}

function render(snap) {
  renderLogin(snap);

  $('summary').textContent = snap.needsLogin
    ? '로그인 필요'
    : snap.updated
      ? `${snap.login} · 저장소 ${snap.repoCount}개 · 열린 PR ${snap.prCount}건 · 내 리뷰 대기 ${snap.needsMeCount}건 · ${snap.updated} 갱신`
      : '불러오는 중…';

  const prs = $('only-mine').checked ? snap.prs.filter((p) => p.involved) : snap.prs;
  const rows = $('rows');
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

  $('table').hidden = snap.needsLogin;
  $('empty').hidden = snap.needsLogin || prs.length > 0;

  const footer = $('footer-text');
  const errors = snap.needsLogin ? [] : snap.errors;
  $('org-help').hidden = snap.needsLogin || !snap.needsOrgApproval;
  if (errors.length > 0) {
    footer.className = 'error';
    footer.textContent = errors.join('\n');
  } else {
    footer.className = '';
    footer.textContent = snap.needsLogin
      ? ''
      : snap.load.length > 0
        ? '리뷰 대기 현황: ' + snap.load.map((l) => `${l.name} ${l.count}건`).join(' · ')
        : '리뷰 대기 현황: 대기 중인 리뷰 요청 없음';
  }
}

async function load() {
  render(await invoke('get_snapshot'));
}

$('refresh').addEventListener('click', () => {
  $('summary').textContent = '갱신 중…';
  invoke('refresh');
});
$('only-mine').addEventListener('change', load);

// ---------------------------------------------------------------- 로그인

let loginPending = false;
let loginVisible = false;
let installStarted = false;

function renderLogin(snap) {
  const wasVisible = loginVisible;
  loginVisible = snap.needsLogin;
  $('login').hidden = !loginVisible;
  if (!loginVisible) {
    setLoginPending(false);
    installStarted = false;
    return;
  }
  if (!wasVisible) refreshLoginStatus();
}

// PC 상태에 맞는 다음 단계 하나만 보여준다: GitHub CLI가 있으면 로그인, 없으면 설치.
async function refreshLoginStatus() {
  if (!loginVisible || loginPending) return;
  const status = await invoke('login_status');
  $('login-checking').hidden = true;
  $('login-gh').hidden = !status.ghInstalled;
  $('login-install').hidden = status.ghInstalled;
  $('login-alt').hidden = !status.appLoginAvailable;
  if (status.ghInstalled && installStarted) {
    installStarted = false;
    showLoginError('');
  }
}

// 설치가 끝나면 화면이 알아서 로그인 단계로 넘어가도록 주기적으로 다시 확인한다.
setInterval(() => { if (installStarted) refreshLoginStatus(); }, 3000);

function setLoginPending(pending) {
  loginPending = pending;
  $('login-idle').hidden = pending;
  $('login-pending').hidden = !pending;
}

function showLoginError(message) {
  $('login-error').textContent = message || '';
  $('login-error').hidden = !message;
}

async function startLogin(command, button) {
  showLoginError('');
  button.disabled = true;
  try {
    const info = await invoke(command);
    $('login-code').textContent = info.userCode;
    $('login-uri').textContent = info.verificationUri;
    setLoginPending(true);
  } catch (message) {
    showLoginError(String(message));
  } finally {
    button.disabled = false;
  }
}

$('login-gh-start').addEventListener('click', (e) => startLogin('gh_login_start', e.currentTarget));
$('login-start').addEventListener('click', (e) => startLogin('login_start', e.currentTarget));

$('login-install-start').addEventListener('click', async () => {
  const how = await invoke('install_gh');
  installStarted = true;
  $('login-install-note').hidden = false;
  $('login-install-note').textContent = how === 'terminal'
    ? '열린 창에서 설치가 진행됩니다. 권한을 묻는 창이 뜨면 허용하세요. 설치가 끝나면 이 화면이 자동으로 다음 단계로 넘어갑니다.'
    : '브라우저에 열린 페이지에서 설치 파일을 내려받아 설치하세요. 설치가 끝나면 이 화면이 자동으로 다음 단계로 넘어갑니다.';
});

$('login-copy').addEventListener('click', async () => {
  await navigator.clipboard.writeText($('login-code').textContent);
  $('login-copy').textContent = '복사됨';
  setTimeout(() => { $('login-copy').textContent = '코드 복사'; }, 1500);
});

$('login-cancel').addEventListener('click', async () => {
  await invoke('login_cancel');
  setLoginPending(false);
  refreshLoginStatus();
});

listen('login-result', (e) => {
  if (!loginPending) return;
  setLoginPending(false);
  if (e.payload.ok) {
    $('summary').textContent = '로그인됨. 불러오는 중…';
  } else {
    showLoginError(e.payload.message);
    refreshLoginStatus();
  }
});

// ---------------------------------------------------------------- 설정

const DAY_NAMES = ['일', '월', '화', '수', '목', '금', '토'];
let repos = [];
let loadedConfig = null;

function showView(name) {
  $('view-list').hidden = name !== 'list';
  $('view-settings').hidden = name !== 'settings';
}

function showSettingsError(message) {
  $('settings-error').textContent = message || '';
  $('settings-error').hidden = !message;
}

function renderRepos() {
  const list = $('repo-list');
  list.replaceChildren();
  if (repos.length === 0) {
    const li = document.createElement('li');
    li.className = 'muted';
    li.textContent = '아직 추가한 저장소가 없습니다.';
    list.append(li);
    return;
  }
  repos.forEach((repo, index) => {
    const li = document.createElement('li');
    const name = document.createElement('span');
    name.textContent = repo;
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.textContent = '삭제';
    remove.addEventListener('click', () => {
      repos.splice(index, 1);
      renderRepos();
    });
    li.append(name, remove);
    list.append(li);
  });
}

/** "owner/name", GitHub 주소, git 주소를 "owner/name"으로 정리한다. 해석할 수 없으면 null. */
function parseRepo(text) {
  let s = text.trim();
  const at = s.toLowerCase().indexOf('github.com');
  if (at >= 0) s = s.slice(at + 'github.com'.length);
  s = s.replace(/^[/:]+|[/:]+$/g, '').replace(/\.git$/i, '');
  const parts = s.split('/').filter(Boolean);
  return parts.length >= 2 ? `${parts[0]}/${parts[1]}` : null;
}

function addRepo() {
  const input = $('repo-input');
  if (!input.value.trim()) return;
  const repo = parseRepo(input.value);
  if (!repo) {
    showSettingsError(`저장소 주소를 해석하지 못했습니다: ${input.value.trim()}`);
    return;
  }
  showSettingsError('');
  if (!repos.some((r) => r.toLowerCase() === repo.toLowerCase())) repos.push(repo);
  input.value = '';
  renderRepos();
}

async function openSettings() {
  showSettingsError('');
  let data;
  try {
    data = await invoke('get_settings');
  } catch (message) {
    showView('settings');
    showSettingsError(String(message));
    return;
  }
  const c = data.config;
  loadedConfig = c;
  repos = [...c.repos];
  renderRepos();

  $('account').textContent = data.needsLogin
    ? '로그인되지 않음'
    : `${data.login ?? '확인 중'} · ${data.auth === 'app' ? '앱에서 로그인' : 'GitHub CLI(gh) 로그인 사용'}`;
  $('logout').hidden = data.auth !== 'app';
  $('app-permissions').hidden = data.auth !== 'app';

  $('remind').value = c.remindMinutes;
  $('re-remind').value = c.reRequestRemindMinutes;
  $('work-start').value = c.workStart;
  $('work-end').value = c.workEnd;
  $('notify-bots').checked = c.notifyBots;
  $('stale').value = c.staleDays;
  $('draft-stale').value = c.draftStaleDays;
  $('refresh-min').value = c.refreshMinutes;
  $('autostart').checked = data.autostart;
  $('config-path').textContent = data.configPath;

  const days = $('days');
  days.replaceChildren();
  // 월요일부터 보여준다. 값은 0=일요일 … 6=토요일.
  for (const day of [1, 2, 3, 4, 5, 6, 0]) {
    const label = document.createElement('label');
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.value = String(day);
    box.checked = c.workDays.includes(day);
    label.append(box, ' ' + DAY_NAMES[day]);
    days.append(label);
  }
  showView('settings');
  document.querySelector('main.settings').scrollTop = 0;
}

async function saveSettings() {
  // 입력란에 적어 두고 "추가"를 누르지 않은 저장소도 함께 저장한다
  if ($('repo-input').value.trim()) {
    addRepo();
    if ($('repo-input').value.trim()) return;
  }
  const number = (id, fallback) => {
    const n = parseInt($(id).value, 10);
    return Number.isFinite(n) ? n : fallback;
  };
  const config = {
    ...loadedConfig,
    repos,
    remindMinutes: number('remind', loadedConfig.remindMinutes),
    reRequestRemindMinutes: number('re-remind', loadedConfig.reRequestRemindMinutes),
    workDays: [...$('days').querySelectorAll('input:checked')].map((b) => Number(b.value)),
    workStart: $('work-start').value,
    workEnd: $('work-end').value,
    notifyBots: $('notify-bots').checked,
    staleDays: number('stale', loadedConfig.staleDays),
    draftStaleDays: number('draft-stale', loadedConfig.draftStaleDays),
    refreshMinutes: number('refresh-min', loadedConfig.refreshMinutes),
  };
  try {
    await invoke('save_settings', { config, autostart: $('autostart').checked });
  } catch (message) {
    showSettingsError(String(message));
    return;
  }
  showView('list');
  $('summary').textContent = '갱신 중…';
}

$('open-settings').addEventListener('click', openSettings);
$('settings-cancel').addEventListener('click', () => showView('list'));
$('settings-save').addEventListener('click', saveSettings);
$('repo-add').addEventListener('click', addRepo);
$('repo-input').addEventListener('keydown', (e) => { if (e.key === 'Enter') addRepo(); });
$('open-config').addEventListener('click', () => invoke('open_config_file'));
$('org-open').addEventListener('click', () => invoke('open_app_permissions'));
$('app-permissions').addEventListener('click', () => invoke('open_app_permissions'));
$('logout').addEventListener('click', async () => {
  await invoke('logout');
  showView('list');
});

// ---------------------------------------------------------------- 시작

document.addEventListener('contextmenu', (e) => {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
});
listen('snapshot-updated', load);
listen('open-settings', openSettings);
load();
if (location.hash === '#settings') openSettings();
