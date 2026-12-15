# pr-nudge

관심 있는 GitHub 저장소의 PR 상태를 트레이(메뉴 막대)에서 보여주고, 내 리뷰를 기다리는 PR을 리뷰할 때까지 계속 알려주는 데스크톱 앱입니다. Windows와 macOS에서 동작합니다.

- 저장소별 열린 PR을 **지금 누구 차례인지** 기준으로 묶어 보여줍니다.
- 내 리뷰를 기다리는 PR은 리뷰할 때까지 주기적으로 알림을 띄웁니다. 재리뷰 요청은 더 자주 알립니다.
- 내 PR에 리뷰가 달리거나 머지 가능해지면 바로 알립니다.
- 알림이나 목록을 누르면 브라우저에서 해당 PR이 열립니다.

## GitHub 로그인

[GitHub CLI](https://cli.github.com)의 로그인을 씁니다. 터미널을 열 필요는 없습니다.

- **이미 `gh auth login`으로 로그인돼 있으면** 아무것도 하지 않아도 됩니다.
- **GitHub CLI는 있는데 로그인이 안 돼 있으면** 대시보드의 **GitHub로 로그인**을 누릅니다. 브라우저가 열리고, 화면에 나온 코드를 입력해 승인하면 끝납니다. 앱이 `gh auth login`을 대신 실행하는 것이라 토큰은 GitHub CLI가 보관합니다.
- **GitHub CLI가 없으면** **GitHub CLI 설치**를 누릅니다. Windows는 winget, macOS는 Homebrew로 설치하고, 둘 다 없으면 다운로드 페이지를 엽니다. 설치가 끝나면 화면이 로그인 단계로 넘어갑니다.

앱은 토큰을 메모리에만 두고, 본인이 접근할 수 있는 저장소만 조회됩니다.

### GitHub CLI 없이 로그인

로그인 화면 아래의 **GitHub CLI 없이 로그인**은 pr-nudge 자체 OAuth 앱(`src-tauri/src/auth.rs`의 `CLIENT_ID`)으로 승인을 받고, 토큰을 OS 자격 증명 저장소(Windows 자격 증명 관리자, macOS 키체인)에 저장합니다. 조직이 OAuth 앱 접근을 제한하고 있으면 조직 관리자가 pr-nudge 앱을 승인해야 그 조직의 저장소가 보입니다. 개인 저장소만 볼 때나 조직 승인을 받은 뒤에 쓰기 좋습니다.

## 설치

Actions 탭의 `build` 워크플로를 수동 실행하면 Windows 설치 파일(`.exe`)과 macOS 디스크 이미지(`.dmg`)가 아티팩트로 올라옵니다.

- **Windows**: 설치 파일을 실행합니다. 서명이 없어 SmartScreen 경고가 뜰 수 있습니다.
- **macOS**: 앱을 응용 프로그램 폴더로 옮긴 뒤, 서명이 없으므로 한 번 격리 속성을 지웁니다.

  ```sh
  xattr -cr /Applications/pr-nudge.app
  ```

처음 실행한 뒤 트레이 아이콘 메뉴의 **설정**에서 감시할 저장소를 추가하세요.

## 사용법

- **트레이 아이콘**: 빨간 원의 숫자가 내 리뷰를 기다리는 PR 수입니다. 없으면 초록 체크입니다.
- **아이콘 클릭**: Windows는 왼쪽 클릭으로 대시보드를 여닫고 우클릭으로 메뉴를 엽니다. macOS는 클릭하면 메뉴가 열립니다.
- **메뉴**: 내 리뷰 대기 PR 바로가기, 대시보드, 새로고침, 설정, 종료.
- **대시보드**: 행을 더블클릭하면 PR이 열립니다. "오늘은 그만"은 그 PR의 알림을 내일까지 끕니다. 재리뷰 요청이 오면 다시 켜집니다.

### 대시보드 묶음

| 묶음 | 의미 |
|---|---|
| 내 리뷰가 필요함 | 나 또는 내가 속한 팀에 리뷰가 요청됨 |
| 내 PR | 내가 만든 PR. 상태 칸에 누구를 기다리는지 표시 |
| 리뷰어를 기다리는 중 | 다른 사람의 리뷰 대기 |
| 작성자가 조치할 차례 | 변경 요청 받음, CI 실패, 충돌, 리뷰어 미지정 |
| 머지 가능 | 승인됐고 막는 문제가 없음 |
| Draft | 작업 중. 리뷰가 요청돼 있어도 알리지 않음 |

오래 움직임이 없는 PR은 흐리게 표시되고 상태에 "N일 방치"가 붙습니다. 창 아래에는 리뷰어별 대기 건수가 나옵니다.

## 설정

트레이 메뉴나 대시보드의 **설정**에서 저장소, 알림 주기와 시간대, 방치 기준, 자동 실행, 계정을 바꿉니다. 저장하면 바로 반영됩니다. 값은 아래 파일에 저장되며 직접 고쳐도 됩니다.

| OS | 위치 |
|---|---|
| Windows | `%APPDATA%\dev.prnudge.desktop\config.json` |
| macOS | `~/Library/Application Support/dev.prnudge.desktop/config.json` |

| 항목 | 기본값 | 설명 |
|---|---|---|
| `repos` | `[]` | 감시할 저장소. `owner/name` 또는 GitHub 주소 |
| `pollSeconds` | 60 | 알림함 변화 확인 주기. 60 미만은 60으로 처리 |
| `refreshMinutes` | 5 | 변화가 없어도 전체 상태를 다시 읽는 주기 |
| `remindMinutes` | 120 | 리뷰 대기 PR 반복 알림 주기 |
| `reRequestRemindMinutes` | 60 | 재리뷰 요청 반복 알림 주기 |
| `workDays` | `[1,2,3,4,5]` | 알림을 띄울 요일 (0=일 … 6=토) |
| `workStart` / `workEnd` | 09:00 / 18:00 | 알림을 띄울 시간대. 그 외 시간의 소식은 다음 근무 시간에 전달 |
| `staleDays` | 5 | 방치로 표시하는 무활동 일수 |
| `draftStaleDays` | 10 | Draft를 방치로 표시하는 일수 |
| `notifyBots` | false | 봇이 만든 PR의 리뷰 요청도 알릴지 |

`PR_NUDGE_DIR` 환경 변수를 주면 그 폴더의 설정과 상태 파일을 씁니다. `PR_NUDGE_GH`로 GitHub CLI의 경로를 직접 지정할 수 있습니다. `PR_NUDGE_NO_GH`를 주면 GitHub CLI 로그인을 무시하고 앱 로그인만 씁니다.

## 동작 방식

- 1분마다 GitHub 알림함에 변화가 있는지만 조건부 요청으로 확인합니다. 변화가 없으면 GitHub 호출 한도를 쓰지 않습니다.
- 변화가 있거나 `refreshMinutes`가 지나면 저장소당 요청 1회로 PR 상태를 읽습니다.
- 조회와 알림은 Rust 백그라운드 스레드가 맡습니다. 대시보드 창은 열 때만 만들고 닫으면 없애므로, 평소에는 화면 엔진이 메모리를 쓰지 않습니다.
- 호출 한도가 500 아래로 내려가면 전체 갱신 주기를 4배로 늘립니다.

## 개발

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

| 실행 인자 | 동작 |
|---|---|
| (없음) | 트레이에서 실행 |
| `--show` | 대시보드를 연 채로 실행 |
| `--settings` | 설정 화면을 연 채로 실행 |
| `--once` | 한 번 조회해 표준 출력에 요약을 쓰고 종료 |

| 경로 | 내용 |
|---|---|
| `src-tauri/src/model.rs` | PR 모델과 "누구 차례" 분류 |
| `src-tauri/src/auth.rs` | 로그인과 토큰 보관 |
| `src-tauri/src/github.rs` | GitHub 조회 |
| `src-tauri/src/engine.rs` | 주기 조회와 알림 규칙 |
| `src-tauri/src/main.rs` | 트레이, 알림, 창, 화면에 넘기는 데이터 |
| `ui/` | 대시보드 화면 (빌드 단계 없는 HTML/CSS/JS) |
| `legacy/` | 처음 만든 Windows 전용 버전(C#). 새 버전 검증이 끝나면 지울 예정 |
| `spike/` | 알림 클릭 감지 시험판 |

## 제한

- github.com만 지원합니다(GitHub Enterprise Server 미지원).
- 저장소당 최근 갱신된 열린 PR 100건까지 읽습니다.
- 나와 무관한 PR의 변화는 최대 `refreshMinutes`만큼 늦게 반영됩니다.
- Windows에서 알림 클릭은 알림이 화면에 떠 있는 동안만 PR을 엽니다. 알림 센터로 넘어간 뒤에는 트레이 메뉴에서 여세요.
