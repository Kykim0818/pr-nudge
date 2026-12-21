# PR Nudge

[![최신 버전](https://img.shields.io/github/v/release/Kykim0818/pr-nudge?label=%EC%B5%9C%EC%8B%A0%20%EB%B2%84%EC%A0%84)](https://github.com/Kykim0818/pr-nudge/releases/latest)
[![라이선스](https://img.shields.io/github/license/Kykim0818/pr-nudge?label=%EB%9D%BC%EC%9D%B4%EC%84%A0%EC%8A%A4)](LICENSE)
![지원 OS](https://img.shields.io/badge/OS-Windows%20%7C%20macOS-blue)

내가 봐야 할 GitHub PR을 알려 주는 데스크톱 알리미입니다.

*A small desktop app that shows which GitHub pull requests are waiting on you and keeps reminding you until you review them. The interface is in Korean.*

<img src="docs/bar-todo.jpg" width="380" alt="확인할 PR이 있을 때">

<img src="docs/bar-clear.jpg" width="380" alt="확인할 PR이 없을 때">

- 내 차례인 PR이 몇 개인지 항상 표시
- 리뷰 요청은 리뷰할 때까지 다시 알림
- 내 PR에 리뷰가 달리거나 머지할 수 있게 되면 알림
- 누르면 브라우저에서 PR 열기
- github.com 말고는 어디와도 통신하지 않음

## 내려받기

| OS | 설치 파일 | 상태 |
|---|---|---|
| Windows 10 / 11 | [PR-Nudge-Setup.exe](https://github.com/Kykim0818/pr-nudge/releases/latest/download/PR-Nudge-Setup.exe) | 사용 중 |
| macOS | [PR-Nudge.dmg](https://github.com/Kykim0818/pr-nudge/releases/latest/download/PR-Nudge.dmg) | 빌드는 되는데 아직 실제로 써 보지는 못했습니다 |

항상 최신 버전이 받아집니다. 이전 버전과 바뀐 내용은 [릴리스 목록](https://github.com/Kykim0818/pr-nudge/releases)에 있습니다.

- **Windows**: 코드 서명이 없어 SmartScreen 경고가 뜰 수 있습니다. **추가 정보** → **실행**을 누르세요.
- **macOS**: 응용 프로그램 폴더로 옮긴 뒤 처음 한 번만 `xattr -cr "/Applications/PR Nudge.app"`을 실행하세요.

새 버전이 나오면 앱이 알려 주고, 누르면 설치됩니다. github.com만 지원합니다(GitHub Enterprise Server는 안 됩니다).

## 시작하기

1. **GitHub 로그인**: [GitHub CLI](https://cli.github.com)로 이미 로그인돼 있으면 그대로 씁니다. 아니면 화면의 버튼으로 로그인하세요.
2. **볼 저장소 고르기**: 목록에서 하나 이상 고르면 작은 창이 뜹니다.

숫자는 **확인할 PR**(리뷰 요청, 내 PR의 CI 실패·변경 요청·새 댓글, 머지 가능 등)과 **기다리는 PR**(내 PR 중 리뷰어 차례인 것)입니다.

## 버그와 제안

[Issues](https://github.com/Kykim0818/pr-nudge/issues)에 남겨 주세요. 앱 버전(설정 > 기타)과 OS를 함께 적어 주시면 도움이 됩니다.

## 더 알아보기

<details>
<summary><b>사용법</b></summary>

### 작은 창

<img src="docs/bar-open.jpg" width="380" alt="목록을 펼친 작은 창">

| 자리 | 내용 |
|---|---|
| 동그라미 | 확인할 PR의 수. 없으면 초록 체크. 누르면 목록이 펼쳐집니다 |
| 둘째 줄 | 왜 확인해야 하는지와, 가장 오래 기다린 PR이 얼마나 됐는지 |
| 핀 스위치 | 항상 다른 창 위에 둘지 |
| 네모 버튼 | 전체 보기 창 열기 |
| – | 트레이로 숨기기. 설정에서 "작업표시줄로 최소화"로 바꿀 수 있습니다 |
| 아래 줄 | 알림 잠시 끄기(종), 마지막으로 확인한 시각, 설정(톱니) |

끌어서 옮길 수 있고 위치를 기억합니다.

### 확인할 PR로 세는 것

한 PR에 이유가 여러 개여도 하나로 셉니다.

| 이유 | 해당하는 PR |
|---|---|
| 리뷰 | 나 또는 내 팀에 리뷰가 요청된 남의 PR (재요청 포함) |
| Draft | 내 Draft PR |
| CI 실패, 충돌 | 내 PR의 검사가 실패했거나 충돌이 있음 |
| 머지 가능 | 내 PR이 승인돼서 바로 머지할 수 있음 |
| 변경 요청 | 내 PR에 변경 요청이 달림 |
| 댓글 | 내가 마지막으로 손댄 뒤에 다른 사람이 내 PR에 댓글을 닮 |
| 리뷰어 지정 | 내 PR에 리뷰어가 없거나 승인이 모자람 |

봇이 단 댓글은 세지 않습니다. 봇이 만든 PR의 리뷰 요청은 설정에서 켰을 때만 셉니다.

### 알림

| 언제 | 동작 |
|---|---|
| 리뷰 요청이나 재요청이 옴 | 바로 알림 |
| 리뷰 요청을 아직 처리하지 않음 | 설정한 간격(기본 60분)마다 다시 알림 |
| 내 PR에 리뷰가 달림, 머지 가능해짐 | 바로 알림 |

- 설정한 요일과 시간(기본 평일 08:30~17:30)에만 띄웁니다. 그 밖의 시간에 온 소식은 모아 두었다가 다음 알림 시간에 한 번에 전합니다.
- 알림이 오면 확인할 때까지 작은 창과 트레이 아이콘이 깜빡입니다. 숨겨 둔 창은 하던 작업을 방해하지 않고 다시 뜹니다.
- **PR 하나만 끄기**: PR 줄 오른쪽의 종 버튼은 그 PR의 반복 알림을 내일까지 끕니다.
- **전체 잠시 끄기**: 아래 줄의 종을 누르면 1시간, 2시간, 오늘 중에 고릅니다.

### 트레이

<img src="docs/tray.png" width="256" alt="트레이 아이콘: 할 일 없음, 1개, 3개, 9개 넘음, 오류">

배지가 상태입니다. 빨간 숫자는 확인할 PR의 수, 초록 체크는 없음, 회색 느낌표는 오류입니다. 아이콘을 누르면 작은 창이 보이거나 숨고, 오른쪽 클릭하면 메뉴가 열립니다(macOS는 클릭하면 메뉴). 종료는 이 메뉴에 있습니다.

Windows는 트레이 아이콘을 `^` 안에 숨겨 두는 경우가 많습니다. 밖으로 끌어내 두면 늘 보입니다.

### 전체 보기

연결된 저장소의 열린 PR 전체를 누구 차례인지에 따라 묶어서 보여 주는 큰 창입니다. 내가 관여하지 않은 PR도 여기서는 보입니다. 오래 변화가 없는 PR은 흐리게 표시됩니다.

### 업데이트

새 버전이 나오면 작은 창 아래에 파란 줄이 생깁니다. 원할 때 누르면 되고, 알아서 설치되지는 않습니다. 설정과 로그인은 그대로 유지됩니다. 바뀐 내용은 [릴리스 목록](https://github.com/Kykim0818/pr-nudge/releases)에 적습니다.

</details>

<details>
<summary><b>설정</b></summary>

<img src="docs/settings.jpg" width="560" alt="설정 화면">

작은 창의 톱니나 트레이 메뉴로 엽니다. 바꾸면 바로 저장됩니다.

값은 아래 파일에 저장되며 직접 고쳐도 됩니다. 기본값은 파일에 그 항목이 없을 때만 쓰이고, 앱을 업데이트해도 이미 적힌 값은 바뀌지 않습니다.

| OS | 위치 |
|---|---|
| Windows | `%APPDATA%\dev.prnudge.desktop\config.json` |
| macOS | `~/Library/Application Support/dev.prnudge.desktop/config.json` |

| 항목 | 기본값 | 설명 |
|---|---|---|
| `repos` | `[]` | 연결할 저장소. `owner/name` 또는 GitHub 주소 |
| `pollSeconds` | 60 | 변화가 있는지 확인하는 주기. 60 미만은 60으로 처리 |
| `refreshMinutes` | 5 | 변화가 없어도 전체 상태를 다시 읽는 주기 |
| `remindMinutes` | 60 | 리뷰 요청 반복 알림 주기 |
| `workDays` | `[1,2,3,4,5]` | 알림을 띄울 요일 (0=일 … 6=토) |
| `workStart` / `workEnd` | 08:30 / 17:30 | 알림을 띄울 시간대 |
| `staleDays` | 5 | 이 일수 넘게 변화가 없으면 오래된 PR로 표시 |
| `draftStaleDays` | 10 | Draft를 오래된 PR로 표시하는 일수 |
| `notifyBots` | false | 봇이 만든 PR의 리뷰 요청도 세고 알릴지 |
| `showBarOnNews` | true | 알림이 올 때 숨겨 둔 작은 창을 다시 띄울지 |
| `autostart` | (없음) | 컴퓨터를 켤 때 자동으로 시작할지 |
| `theme` | "system" | 화면 색. `system`, `light`, `dark` |
| `hideTo` | "tray" | 작은 창의 –를 눌렀을 때 가는 곳. `tray` 또는 `taskbar` |

| 환경 변수 | 동작 |
|---|---|
| `PR_NUDGE_DIR` | 설정과 상태 파일을 이 폴더에 둡니다 |
| `PR_NUDGE_GH` | GitHub CLI의 경로를 직접 지정합니다 |
| `PR_NUDGE_NO_GH` | GitHub CLI 로그인을 무시하고 앱 로그인만 씁니다 |

</details>

<details>
<summary><b>로그인과 개인정보</b></summary>

기본은 GitHub CLI의 로그인을 그대로 쓰는 방식입니다. 토큰은 GitHub CLI가 보관하고 앱은 메모리에만 둡니다. GitHub CLI가 없으면 첫 화면의 **GitHub CLI 설치** 버튼으로 설치할 수 있습니다.

**GitHub CLI 없이 로그인**도 있습니다. PR Nudge의 OAuth 앱으로 `repo`, `read:org` 권한을 승인받고, 토큰을 OS 자격 증명 저장소(Windows 자격 증명 관리자, macOS 키체인)에 저장합니다. 조직이 외부 OAuth 앱을 제한하면 그 조직의 저장소가 보이지 않으니, 그런 조직에서는 GitHub CLI 방식을 쓰세요.

- 통신하는 곳은 github.com뿐입니다. PR 조회와 새 버전 확인에만 씁니다.
- 사용 기록을 수집하거나 다른 서버로 보내지 않습니다.
- 로그인한 계정이 볼 수 있는 저장소만 읽습니다. 저장소에 쓰는 동작은 하지 않습니다.

</details>

<details>
<summary><b>문제가 있을 때, 제거</b></summary>

| 증상 | 이렇게 해 보세요 |
|---|---|
| 저장소가 목록에 안 보임 | 조직이 외부 OAuth 앱을 제한하는 경우입니다. GitHub CLI 방식으로 로그인하세요 |
| 숫자가 늦게 바뀜 | 트레이 메뉴의 **지금 새로고침**을 누르세요. 내가 관여하지 않은 PR은 최대 5분 늦을 수 있습니다 |
| 알림을 눌러도 PR이 안 열림 | Windows에서는 알림이 화면에 떠 있는 동안만 열립니다. 그 뒤에는 트레이 메뉴에서 여세요 |
| 트레이 아이콘이 안 보임 | 작업표시줄의 `^` 안에 있습니다. 밖으로 끌어내 두세요 |

저장소당 최근 열린 PR 100건까지 읽습니다. 화면은 한국어만 있습니다.

**제거**: Windows는 설정 > 앱에서 PR Nudge를 제거하고, macOS는 응용 프로그램 폴더에서 앱을 지웁니다. 설정 파일은 남으니 함께 지우려면 위 "설정"의 폴더를 지우세요. GitHub CLI 없이 로그인했다면 제거하기 전에 설정에서 로그아웃하세요. 저장된 토큰도 지워집니다.

</details>

<details>
<summary><b>직접 빌드와 개발</b></summary>

Rust와 Node.js가 필요합니다. Windows는 Visual Studio Build Tools(C++)도 필요합니다.

```sh
npm install
```

```sh
npx tauri dev
```

```sh
cargo test --manifest-path src-tauri/Cargo.toml
```

```sh
npx tauri build
```

빌드는 업데이트 파일에 서명하므로 환경 변수 `TAURI_SIGNING_PRIVATE_KEY`가 있어야 합니다. 포크에서는 `npx tauri signer generate`로 키를 만들어, 공개 키를 `src-tauri/tauri.conf.json`의 `plugins.updater.pubkey`에 넣고 `endpoints`를 자신의 저장소로 바꾼 뒤, 비밀 키를 저장소 비밀값 `TAURI_SIGNING_PRIVATE_KEY`로 등록하세요.

| 워크플로 | 언제 돌아가나 | 결과 |
|---|---|---|
| `build` | Actions 탭에서 수동 실행 | 두 OS의 설치 파일이 아티팩트로 올라옴 |
| `release` | 버전 태그(`v1.2.3`)를 푸시 | 설치 파일과 업데이트 정보가 초안 릴리스에 올라옴 |

| 경로 | 내용 |
|---|---|
| `src-tauri/src/model.rs` | PR 모델과 "누구 차례" 분류, 확인할 PR 판정 |
| `src-tauri/src/auth.rs` | 로그인과 토큰 보관 |
| `src-tauri/src/github.rs` | GitHub 조회 |
| `src-tauri/src/engine.rs` | 주기 조회와 알림 규칙 |
| `src-tauri/src/config.rs` | 설정 파일 읽기와 쓰기 |
| `src-tauri/src/main.rs` | 트레이, 알림, 창, 화면에 넘기는 데이터 |
| `src-tauri/src/update.rs` | 새 버전 확인과 설치 |
| `src-tauri/src/practice.rs` | 연습 모드의 상황들 |
| `ui/` | 작은 창, 전체 보기, 설정 화면 (빌드 단계 없는 HTML/CSS/JS) |

**연습 모드**

리뷰 요청이 마침 와 있지 않아도 알림과 숫자가 제대로 나오는지 볼 수 있게, GitHub 대신 정해 둔 상황을 재생합니다. 창, 트레이, 알림은 실제로 동작합니다. 설정과 기록을 임시 폴더에 따로 두므로 평소 쓰는 PR Nudge를 켜 둔 채로 실행할 수 있습니다.

```powershell
& "$env:LOCALAPPDATA\PR Nudge\pr-nudge.exe" --practice
```

상황은 트레이 메뉴의 "연습 상황"에서 바꿉니다. 같은 상황을 다시 고르면 처음부터 다시 시작합니다. `--practice=many`처럼 시작할 상황을 정할 수도 있습니다.

| 상황 | 일어나는 일 |
|---|---|
| `request` 리뷰 요청 도착 | 10초 뒤 리뷰 요청 1건 |
| `remind` 다시 알림 | 리뷰 요청 1건, 1분마다 다시 알림 |
| `many` 여러 건 | 리뷰 3건과 내 PR 2건으로 시작 |
| `mine` 내 PR 소식 | 10초 뒤 리뷰 도착, 25초 뒤 머지 가능 |
| `afterhours` 근무 시간 밖 | 40초 동안 쌓았다가 한 번에 알림 |
| `login` 로그인 풀림 | 15초 뒤 로그인이 풀림 |
| `error` 조회 오류 | 15초 뒤부터 30초 동안 조회 실패 |

연습 모드에서는 새 버전 확인, 자동 실행 등록, 로그아웃을 하지 않습니다. 가짜 PR을 누르면 이 저장소가 열립니다.

| 실행 인자 | 동작 |
|---|---|
| `--practice`, `--practice=상황` | 연습 모드로 시작 |
| `--autostart` | 자동 실행이 붙이는 표시. 첫 설정이 안 끝났어도 작은 창으로 시작 |
| `--settings` | 설정 화면을 연 채로 실행 |
| `--once` | 한 번 조회해 표준 출력에 요약을 쓰고 종료 |

동작 방식은 이렇습니다.

- 1분마다 GitHub 알림함에 변화가 있는지만 조건부 요청으로 확인합니다. 변화가 없으면 호출 한도를 쓰지 않습니다.
- 변화가 있거나 `refreshMinutes`가 지나면 저장소당 요청 1회로 PR 상태를 읽습니다.
- 호출 한도가 500 아래로 내려가면 전체 갱신 주기를 4배로 늘립니다.
- 새 버전은 앱이 켜진 뒤 30초, 그 뒤 6시간마다, 그리고 작은 창이나 설정을 열 때(마지막 확인에서 5분이 지났으면) 확인합니다.

</details>

## 라이선스

[MIT](LICENSE)
