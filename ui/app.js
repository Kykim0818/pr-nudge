// 전체 보기 화면. 상태 계산은 전부 Rust 쪽에서 하고, 여기서는 받은 값을 그리기만 한다.
// invoke, listen, $, el, prRow는 common.js에 있다.

// 이 창이 보여주는 화면. 같은 페이지를 전체 보기 창, 설정 창, 첫 설정 흐름이 함께 쓴다.
let view = location.hash === '#settings' ? 'settings' : location.hash === '#setup' ? 'setup' : 'list';

// ---------------------------------------------------------------- PR 목록

const GROUPS = [
  '리뷰할 PR',
  '내 PR',
  '리뷰 기다리는 PR',
  '작성자가 고칠 PR',
  '머지 가능',
  'Draft',
];

// "나와 관련"은 내가 작성했거나 리뷰에 관여한 PR만, "전체"는 연결된 저장소의 모든 PR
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
  stats.append(stat('확인할 PR', snap.todoCount, snap.todoCount === 0 ? 'green' : 'amber'));
  stats.append(stat('기다리는 PR', snap.waitingCount, 'plain'));
  $('stat-note').textContent = `열린 PR ${snap.prCount} · ${snap.updated} 확인`;
}

function render(snap) {
  renderLogin(snap);
  renderStats(snap);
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
  const noRepos = snap.repoCount === 0;
  $('empty').hidden = snap.needsLogin || prs.length > 0 || !snap.updated;
  $('empty-add').hidden = !noRepos;
  $('empty-text').textContent = noRepos
    ? '연결된 저장소가 없습니다. 하나 이상 연결해야 PR을 보여 주고 알릴 수 있습니다.'
    : hiddenCount > 0
      ? `나와 관련된 PR이 없습니다. 다른 PR ${hiddenCount}건은 "전체"에서 볼 수 있습니다.`
      : '열린 PR이 없습니다.';

  // 저장소가 없다는 것은 위의 빈 화면이 이미 말하고 있다
  const errors = snap.needsLogin ? [] : snap.errors.filter((e) => !(noRepos && e.startsWith('연결된 저장소가 없습니다')));
  $('banner').hidden = errors.length === 0;
  $('banner-text').textContent = errors.join('\n');
  $('org-help').hidden = !snap.needsOrgApproval;

  const footer = $('footer');
  footer.replaceChildren();
  if (!snap.needsLogin && snap.updated) {
    if (snap.load.length === 0) {
      footer.append('기다리는 리뷰 요청이 없습니다');
    } else {
      footer.append('리뷰 대기 중인 사람');
      for (const l of snap.load.slice(0, 8)) footer.append(el('span', 'badge', `${l.name} ${l.count}`));
    }
  }
}

async function load() {
  if (view === 'setup') return refreshSetup();
  if (view === 'settings') return refreshAccount();
  render(await invoke('get_snapshot'));
}

$('refresh').addEventListener('click', () => {
  $('stat-note').textContent = '확인 중…';
  invoke('refresh');
});
$('scope').addEventListener('click', (e) => {
  const picked = e.target.dataset?.scope;
  if (!picked) return;
  scope = picked;
  localStorage.setItem('scope', scope);
  load();
});
$('empty-add').addEventListener('click', () => invoke('open_settings'));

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
    $('stat-note').textContent = '로그인했습니다. 불러오는 중…';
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
  view = name;
  $('view-list').hidden = name !== 'list';
  $('view-setup').hidden = name !== 'setup';
  $('view-settings').hidden = name !== 'settings';
}

function showSettingsError(message) {
  for (const id of ['settings-error', 'setup-error']) {
    $(id).textContent = message || '';
    $(id).hidden = !message;
  }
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
  $('work-start').value = c.workStart;
  $('work-end').value = c.workEnd;
  $('notify-bots').checked = c.notifyBots;
  $('show-bar').checked = c.showBarOnNews !== false;
  $('theme').value = c.theme || 'system';
  $('hide-to').value = c.hideTo === 'taskbar' ? 'taskbar' : 'tray';
  applyTheme($('theme').value);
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
    label.className = 'day';
    label.append(box, el('span', '', DAY_NAMES[day]));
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
  $('setup-done').disabled = config.repos.length === 0;
  $('setup-need').hidden = config.repos.length > 0;
  if (config.repos.length === 0) {
    box.append(view === 'setup'
      ? el('span', 'muted', '아직 연결한 저장소가 없습니다. 아래에서 골라 연결하세요.')
      : el('span', 'warn-text', '연결된 저장소가 없습니다. 하나 이상 연결해야 PR을 보여 주고 알릴 수 있습니다.'));
    return;
  }
  for (const name of config.repos) {
    const chip = el('span', 'chip', name);
    const remove = el('button', '', '×');
    remove.type = 'button';
    remove.title = '연결 끊기';
    remove.addEventListener('click', () => removeRepo(name));
    chip.append(remove);
    box.append(chip);
  }
}

function repoItem(name, note, added) {
  const item = el('div', 'repo-item' + (added ? ' added' : ''));
  item.append(el('span', 'name', name));
  if (note) item.append(el('span', 'badge plain', note));
  item.append(el('span', 'state', added ? '✓ 연결됨' : '연결'));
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
    box.append(repoItem(typed, '입력한 주소', isWatched(typed)));
  }
  for (const repo of matches.slice(0, 50)) {
    box.append(repoItem(repo.name, repo.private ? '비공개' : '', isWatched(repo.name)));
  }

  let note = '';
  if (accessible === null) note = accessibleError || '접근할 수 있는 저장소를 불러오는 중…';
  else if (matches.length > 50) note = `${matches.length - 50}개 더 있습니다. 검색어로 좁혀 보세요.`;
  else if (box.children.length === 0) note = text ? '찾는 저장소가 없습니다. owner/name 형식으로 적으면 직접 연결할 수 있습니다.' : '접근할 수 있는 저장소가 없습니다.';
  if (note) box.append(el('div', 'repo-note', note));
}

let loadingAccessible = false;
async function loadAccessible() {
  if (loadingAccessible) return;
  loadingAccessible = true;
  accessible = null;
  accessibleError = '';
  renderRepoResults();
  try {
    accessible = await invoke('list_repos');
  } catch (message) {
    accessibleError = `저장소 목록을 불러오지 못했습니다: ${message}. 주소를 직접 적어 연결할 수는 있습니다.`;
  }
  loadingAccessible = false;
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
    ? '로그인이 필요합니다'
    : `${data.login ?? '확인 중'} · ${data.auth === 'app' ? 'PR Nudge 앱으로 로그인됨' : 'GitHub CLI로 로그인됨'}`;
  $('logout').hidden = data.needsLogin;
  $('login-open').hidden = !data.needsLogin;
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
  renderRepoResults();
  refreshAccount();
});
$('login-open').addEventListener('click', () => invoke('open_setup'));

/** 설정 창이 열려 있는 동안 로그인 상태가 바뀌면 계정 줄만 다시 그린다. 입력 중인 값은 건드리지 않는다. */
async function refreshAccount() {
  if (!config) return;
  const data = await invoke('get_settings');
  renderAccount(data);
  if (accessible === null && !accessibleError && !data.needsLogin) loadAccessible();
}

// ---- 열기와 입력 연결

/** 저장된 설정을 읽어 입력란을 채운다. 설정 창과 첫 설정 흐름이 함께 쓴다. */
async function loadSettings() {
  showSettingsError('');
  let data;
  try {
    data = await invoke('get_settings');
  } catch (message) {
    showSettingsError(String(message));
    return null;
  }
  config = data.config;
  renderAccount(data);
  $('autostart').checked = data.autostart;
  $('on-top-setting').checked = data.onTop;
  $('config-path').textContent = data.configPath;
  $('version').textContent = data.version;
  showUpdate(data.updateVersion);
  $('repo-input').value = '';
  fillSettings();
  return data;
}

// ---------------------------------------------------------------- 첫 설정
// 로그인이 안 됐거나 저장소가 없는 채로 앱을 열면 나온다. 1단계 로그인, 2단계 저장소 선택.

let setupLoaded = false;

async function refreshSetup() {
  const state = await invoke('setup_state');
  if (view !== 'setup') return;
  $('step-1').className = state.loggedIn ? 'done' : 'now';
  $('step-2').className = state.loggedIn ? 'now' : '';
  $('setup-login').hidden = state.loggedIn;
  $('setup-repos').hidden = !state.loggedIn;
  renderLogin({ needsLogin: !state.loggedIn });
  if (!state.loggedIn) {
    setupLoaded = false;
    return;
  }
  $('setup-account').textContent = state.login ? `✓ ${state.login} 계정으로 로그인됨` : '✓ GitHub에 로그인됨';
  if (!setupLoaded) {
    setupLoaded = true;
    if (await loadSettings()) loadAccessible();
  }
}

$('setup-done').addEventListener('click', async () => {
  $('autostart').checked = $('setup-autostart').checked;
  if (!(await save({}))) return;
  // 이 창은 닫히고 막대가 뜬다
  invoke('finish_setup');
});

function onChange(id, read) {
  $(id).addEventListener('change', () => { if (config) save(read()); });
}
const number = (id, key) => {
  const n = parseInt($(id).value, 10);
  return { [key]: Number.isFinite(n) ? n : config[key] };
};
onChange('remind', () => number('remind', 'remindMinutes'));
onChange('stale', () => number('stale', 'staleDays'));
onChange('draft-stale', () => number('draft-stale', 'draftStaleDays'));
onChange('refresh-min', () => number('refresh-min', 'refreshMinutes'));
onChange('work-start', () => ({ workStart: $('work-start').value }));
onChange('work-end', () => ({ workEnd: $('work-end').value }));
onChange('notify-bots', () => ({ notifyBots: $('notify-bots').checked }));
onChange('show-bar', () => ({ showBarOnNews: $('show-bar').checked }));
onChange('days', () => ({ workDays: [...$('days').querySelectorAll('input:checked')].map((b) => Number(b.value)) }));
onChange('theme', () => { applyTheme($('theme').value); return { theme: $('theme').value }; });
onChange('hide-to', () => ({ hideTo: $('hide-to').value }));
onChange('autostart', () => ({}));
$('on-top-setting').addEventListener('change', () => invoke('set_always_on_top', { onTop: $('on-top-setting').checked }));

$('open-settings').addEventListener('click', () => invoke('open_settings'));
$('open-config').addEventListener('click', () => invoke('open_config_file'));

// 새 버전이 있으면 같은 버튼이 "설치"로 바뀐다
let updateVersion = null;
function showUpdate(version, note, detail) {
  updateVersion = version || null;
  $('check-update').disabled = false;
  $('check-update').textContent = updateVersion ? `새 버전 ${updateVersion} 설치` : '업데이트 확인';
  $('check-update').classList.toggle('primary', !!updateVersion);
  $('update-note').textContent = note || '';
  $('update-note').title = detail || '';
}
$('check-update').addEventListener('click', async () => {
  $('check-update').disabled = true;
  if (updateVersion) {
    $('update-note').textContent = '내려받는 중… 끝나면 앱이 다시 켜집니다.';
    invoke('install_update');
    return;
  }
  $('update-note').textContent = '확인 중…';
  try {
    const found = await invoke('check_update');
    showUpdate(found, found ? '' : '최신 버전입니다.');
  } catch (message) {
    showUpdate(null, '새 버전을 확인하지 못했습니다. 잠시 뒤 다시 눌러 주세요.', String(message));
  }
});
listen('update-state', (e) => { if (e.payload.error) showUpdate(updateVersion, e.payload.error, e.payload.detail); });
$('org-open').addEventListener('click', () => invoke('open_app_permissions'));
$('app-permissions').addEventListener('click', () => invoke('open_app_permissions'));

// ---------------------------------------------------------------- 시작

listen('snapshot-updated', load);
listen('on-top-changed', (e) => { $('on-top-setting').checked = e.payload; });

// 전체 보기를 들여다보면 새 소식을 본 것이다. 막대와 트레이 아이콘, 작업표시줄의 깜빡임을 멈춘다.
const acknowledge = () => { if (view === 'list') invoke('acknowledge'); };
window.addEventListener('focus', acknowledge);
document.documentElement.addEventListener('mouseenter', acknowledge);

showView(view);
if (view === 'setup') {
  // 로그인 안내와 저장소 고르기는 설정 흐름 안에 놓는다
  $('setup-login').append($('login'));
  $('setup-picker').append($('repo-picker'));
}
if (view === 'settings') {
  loadSettings().then((data) => { if (data && !data.needsLogin) loadAccessible(); });
} else {
  load();
}
