// 대시보드 화면. 상태 계산은 전부 Rust 쪽에서 하고, 여기서는 받은 값을 그리기만 한다.
// invoke, listen, $, el, prRow는 common.js에 있다.

// ---------------------------------------------------------------- PR 목록

const GROUPS = [
  '내 리뷰가 필요함',
  '내 PR',
  '리뷰어를 기다리는 중',
  '작성자가 조치할 차례',
  '머지 가능',
  'Draft',
];

// "내 것"은 내가 작성했거나 리뷰에 관여한 PR만, "전체"는 감시 중인 저장소의 모든 PR
let scope = localStorage.getItem('scope') === 'all' ? 'all' : 'mine';

function stat(label, count, tone) {
  const chip = el('span', 'stat ' + tone);
  chip.append(el('b', '', String(count)), label);
  return chip;
}

function renderStats(snap) {
  const stats = $('stats');
  stats.replaceChildren();
  if (snap.needsLogin) {
    $('stat-note').textContent = '로그인 필요';
    return;
  }
  if (!snap.updated) {
    $('stat-note').textContent = '불러오는 중…';
    return;
  }
  const hot = snap.prs.some((p) => p.needsMe && (p.reRequested || p.stale));
  stats.append(stat('리뷰 대기', snap.needsMeCount, snap.needsMeCount === 0 ? 'green' : hot ? 'red' : 'amber'));
  if (snap.myActionCount > 0) stats.append(stat('내 조치 필요', snap.myActionCount, 'amber'));
  if (snap.myReadyCount > 0) stats.append(stat('머지 가능', snap.myReadyCount, 'green'));
  $('stat-note').textContent = `열린 PR ${snap.prCount} · ${snap.updated} 갱신`;
}

function render(snap) {
  renderLogin(snap);
  renderStats(snap);
  $('pin').classList.toggle('on', snap.pinned);
  for (const button of $('scope').children) button.classList.toggle('on', button.dataset.scope === scope);

  const prs = scope === 'mine' ? snap.prs.filter((p) => p.involved) : snap.prs;
  const list = $('list');
  list.replaceChildren();
  let group = -1;
  let card = null;
  for (const pr of prs) {
    if (pr.group !== group) {
      group = pr.group;
      const count = prs.filter((p) => p.group === group).length;
      const head = el('div', 'group-head', GROUPS[group]);
      head.append(el('span', 'n', String(count)));
      card = el('div', 'card');
      list.append(head, card);
    }
    card.append(prRow(pr, { onChange: load }));
  }

  list.hidden = snap.needsLogin;
  const hiddenCount = snap.prs.length - prs.length;
  $('empty').hidden = snap.needsLogin || prs.length > 0 || !snap.updated;
  $('empty').textContent = snap.repoCount === 0
    ? '감시할 저장소가 없습니다. 오른쪽 위 설정에서 저장소를 추가하세요.'
    : hiddenCount > 0
      ? `나와 관련된 PR이 없습니다. "전체"를 누르면 다른 PR ${hiddenCount}건을 볼 수 있습니다.`
      : '열린 PR이 없습니다.';

  const errors = snap.needsLogin ? [] : snap.errors;
  $('banner').hidden = errors.length === 0;
  $('banner-text').textContent = errors.join('\n');
  $('org-help').hidden = !snap.needsOrgApproval;

  const footer = $('footer');
  footer.replaceChildren();
  if (!snap.needsLogin && snap.updated) {
    if (snap.load.length === 0) {
      footer.append('대기 중인 리뷰 요청 없음');
    } else {
      footer.append('리뷰를 쥐고 있는 사람');
      for (const l of snap.load.slice(0, 8)) footer.append(el('span', 'badge', `${l.name} ${l.count}`));
    }
  }
}

async function load() {
  render(await invoke('get_snapshot'));
}

$('refresh').addEventListener('click', () => {
  $('stat-note').textContent = '갱신 중…';
  invoke('refresh');
});
$('scope').addEventListener('click', (e) => {
  const picked = e.target.dataset?.scope;
  if (!picked) return;
  scope = picked;
  localStorage.setItem('scope', scope);
  load();
});
$('pin').addEventListener('click', () => invoke('set_pin', { pinned: !$('pin').classList.contains('on') }));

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
    $('stat-note').textContent = '로그인됨. 불러오는 중…';
  } else {
    showLoginError(e.payload.message);
    refreshLoginStatus();
  }
});

// ---------------------------------------------------------------- 설정
// 저장 버튼이 없다. 값을 바꾸면 바로 저장하고, 거부된 값은 이유를 보여준 뒤 이전 값으로 되돌린다.

const DAY_NAMES = ['일', '월', '화', '수', '목', '금', '토'];
let config = null;       // 마지막으로 저장에 성공한 설정
let accessible = null;   // 접근할 수 있는 저장소 목록. 아직 안 불렀으면 null
let accessibleError = '';

function showView(name) {
  $('view-list').hidden = name !== 'list';
  $('view-settings').hidden = name !== 'settings';
}

function showSettingsError(message) {
  $('settings-error').textContent = message || '';
  $('settings-error').hidden = !message;
}

let savedTimer = 0;
function flashSaved() {
  $('saved').classList.add('show');
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => $('saved').classList.remove('show'), 1400);
}

/** 바뀐 값을 저장한다. 실패하면 화면을 마지막으로 저장된 값으로 되돌린다. */
async function save(changes) {
  const next = { ...config, ...changes };
  try {
    await invoke('save_settings', { config: next, autostart: $('autostart').checked });
  } catch (message) {
    showSettingsError(String(message));
    fillSettings();
    return false;
  }
  config = next;
  showSettingsError('');
  flashSaved();
  return true;
}

function fillSettings() {
  const c = config;
  $('remind').value = c.remindMinutes;
  $('re-remind').value = c.reRequestRemindMinutes;
  $('work-start').value = c.workStart;
  $('work-end').value = c.workEnd;
  $('notify-bots').checked = c.notifyBots;
  $('stale').value = c.staleDays;
  $('draft-stale').value = c.draftStaleDays;
  $('refresh-min').value = c.refreshMinutes;

  const days = $('days');
  days.replaceChildren();
  // 월요일부터 보여준다. 값은 0=일요일 … 6=토요일.
  for (const day of [1, 2, 3, 4, 5, 6, 0]) {
    const label = el('label');
    const box = el('input');
    box.type = 'checkbox';
    box.value = String(day);
    box.checked = c.workDays.includes(day);
    label.append(box, ' ' + DAY_NAMES[day]);
    days.append(label);
  }
  renderWatched();
  renderRepoResults();
}

// ---- 저장소

/** "owner/name", GitHub 주소, git 주소를 "owner/name"으로 정리한다. 해석할 수 없으면 null. */
function parseRepo(text) {
  let s = text.trim();
  const at = s.toLowerCase().indexOf('github.com');
  if (at >= 0) s = s.slice(at + 'github.com'.length);
  s = s.replace(/^[/:]+|[/:]+$/g, '').replace(/\.git$/i, '');
  const parts = s.split('/').filter(Boolean);
  return parts.length >= 2 && !/\s/.test(parts[0] + parts[1]) ? `${parts[0]}/${parts[1]}` : null;
}

const isWatched = (name) => config.repos.some((r) => r.toLowerCase() === name.toLowerCase());

async function addRepo(name) {
  if (isWatched(name)) return;
  if (await save({ repos: [...config.repos, name] })) {
    $('repo-input').value = '';
    fillSettings();
  }
}

async function removeRepo(name) {
  if (await save({ repos: config.repos.filter((r) => r !== name) })) fillSettings();
}

function renderWatched() {
  const box = $('watched');
  box.replaceChildren();
  if (config.repos.length === 0) {
    box.append(el('span', 'muted', '아직 추가한 저장소가 없습니다. 아래에서 골라 추가하세요.'));
    return;
  }
  for (const name of config.repos) {
    const chip = el('span', 'chip', name);
    const remove = el('button', '', '×');
    remove.type = 'button';
    remove.title = '감시 목록에서 빼기';
    remove.addEventListener('click', () => removeRepo(name));
    chip.append(remove);
    box.append(chip);
  }
}

function repoItem(name, note, added) {
  const item = el('div', 'repo-item' + (added ? ' added' : ''));
  item.append(el('span', 'name', name));
  if (note) item.append(el('span', 'badge plain', note));
  item.append(el('span', 'state', added ? '✓ 감시 중' : '추가'));
  if (!added) item.addEventListener('click', () => addRepo(name));
  return item;
}

/** 접근할 수 있는 저장소를 입력한 글자로 걸러서 보여준다. 목록에 없는 주소를 적었으면 직접 추가할 수 있다. */
function renderRepoResults() {
  const box = $('repo-results');
  box.replaceChildren();
  const text = $('repo-input').value.trim();
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const typed = parseRepo(text);

  const matches = (accessible ?? []).filter((r) => words.every((w) => r.name.toLowerCase().includes(w)));
  if (typed && !matches.some((r) => r.name.toLowerCase() === typed.toLowerCase())) {
    box.append(repoItem(typed, '직접 입력', isWatched(typed)));
  }
  for (const repo of matches.slice(0, 50)) {
    box.append(repoItem(repo.name, repo.private ? '비공개' : '', isWatched(repo.name)));
  }

  let note = '';
  if (accessible === null) note = accessibleError || '접근할 수 있는 저장소를 불러오는 중…';
  else if (matches.length > 50) note = `${matches.length - 50}개 더 있습니다. 검색어로 좁혀 보세요.`;
  else if (box.children.length === 0) note = text ? '일치하는 저장소가 없습니다. owner/name 형태로 적으면 직접 추가할 수 있습니다.' : '접근할 수 있는 저장소가 없습니다.';
  if (note) box.append(el('div', 'repo-note', note));
}

async function loadAccessible() {
  accessible = null;
  accessibleError = '';
  renderRepoResults();
  try {
    accessible = await invoke('list_repos');
  } catch (message) {
    accessibleError = `저장소 목록을 불러오지 못했습니다: ${message}. 주소를 직접 적어 추가할 수는 있습니다.`;
  }
  renderRepoResults();
}

$('repo-input').addEventListener('input', renderRepoResults);
$('repo-input').addEventListener('keydown', (e) => {
  if (e.key !== 'Enter') return;
  // 결과가 하나로 좁혀졌으면 그것을, 아니면 적은 주소를 추가한다
  const candidates = [...$('repo-results').querySelectorAll('.repo-item:not(.added) .name')].map((n) => n.textContent);
  const typed = parseRepo($('repo-input').value);
  const pick = candidates.length === 1 ? candidates[0] : typed;
  if (pick) addRepo(pick);
});

// ---- 계정

function renderAccount(data) {
  $('account').textContent = data.needsLogin
    ? '로그인되지 않음'
    : `${data.login ?? '확인 중'} · ${data.auth === 'app' ? 'pr-nudge 앱으로 로그인' : 'GitHub CLI로 로그인'}`;
  $('logout').hidden = data.needsLogin;
  $('app-permissions').hidden = data.auth !== 'app';
  $('logout-confirm').hidden = true;
  $('logout-warning').textContent = data.auth === 'app'
    ? '로그아웃하면 다시 로그인할 때까지 알림이 멈춥니다.'
    : 'GitHub CLI에서 로그아웃합니다. 터미널의 gh 명령도 함께 로그아웃되고, 다시 로그인할 때까지 알림이 멈춥니다.';
}

$('logout').addEventListener('click', () => { $('logout-confirm').hidden = false; });
$('logout-no').addEventListener('click', () => { $('logout-confirm').hidden = true; });
$('logout-yes').addEventListener('click', async () => {
  try {
    await invoke('logout');
  } catch (message) {
    showSettingsError(String(message));
    return;
  }
  accessible = null;
  showView('list');
});

// ---- 열기와 입력 연결

async function openSettings() {
  showSettingsError('');
  showView('settings');
  let data;
  try {
    data = await invoke('get_settings');
  } catch (message) {
    showSettingsError(String(message));
    return;
  }
  config = data.config;
  renderAccount(data);
  $('autostart').checked = data.autostart;
  $('pin-setting').checked = data.pinned;
  $('config-path').textContent = data.configPath;
  $('repo-input').value = '';
  fillSettings();
  document.querySelector('main.settings').scrollTop = 0;
  if (accessible === null && !data.needsLogin) loadAccessible();
}

function onChange(id, read) {
  $(id).addEventListener('change', () => { if (config) save(read()); });
}
const number = (id, key) => {
  const n = parseInt($(id).value, 10);
  return { [key]: Number.isFinite(n) ? n : config[key] };
};
onChange('remind', () => number('remind', 'remindMinutes'));
onChange('re-remind', () => number('re-remind', 'reRequestRemindMinutes'));
onChange('stale', () => number('stale', 'staleDays'));
onChange('draft-stale', () => number('draft-stale', 'draftStaleDays'));
onChange('refresh-min', () => number('refresh-min', 'refreshMinutes'));
onChange('work-start', () => ({ workStart: $('work-start').value }));
onChange('work-end', () => ({ workEnd: $('work-end').value }));
onChange('notify-bots', () => ({ notifyBots: $('notify-bots').checked }));
onChange('days', () => ({ workDays: [...$('days').querySelectorAll('input:checked')].map((b) => Number(b.value)) }));
onChange('autostart', () => ({}));
$('pin-setting').addEventListener('change', () => invoke('set_pin', { pinned: $('pin-setting').checked }));

$('open-settings').addEventListener('click', openSettings);
$('settings-close').addEventListener('click', () => { showView('list'); load(); });
$('open-config').addEventListener('click', () => invoke('open_config_file'));
$('org-open').addEventListener('click', () => invoke('open_app_permissions'));
$('app-permissions').addEventListener('click', () => invoke('open_app_permissions'));

// ---------------------------------------------------------------- 시작

listen('snapshot-updated', load);
listen('open-settings', openSettings);
listen('pinned-changed', (e) => {
  $('pin').classList.toggle('on', e.payload);
  $('pin-setting').checked = e.payload;
});
load();
if (location.hash === '#settings') openSettings();
