# 설정 파일과 환경 변수

설정은 보통 [설정 화면](../README.md#설정)에서 바꿉니다. 이 문서는 파일을 직접 고치거나 실행 환경을 바꾸려는 경우를 위한 것입니다.

## 설정 파일

| OS | 위치 |
|---|---|
| Windows | `%APPDATA%\dev.prnudge.desktop\config.json` |
| macOS | `~/Library/Application Support/dev.prnudge.desktop/config.json` |

설정 화면의 **기타 > 설정 파일 > 파일 열기**로도 열 수 있습니다. 파일을 고치면 다음 조회 때 반영됩니다. 없는 항목은 기본값을 씁니다.

| 항목 | 기본값 | 설명 |
|---|---|---|
| `repos` | `[]` | 연결할 저장소. `owner/name` 또는 GitHub 주소 |
| `pollSeconds` | 60 | 변화가 있는지 확인하는 주기. 60 미만은 60으로 처리 |
| `refreshMinutes` | 5 | 변화가 없어도 전체 상태를 다시 읽는 주기 |
| `remindMinutes` | 60 | 리뷰 요청(재요청 포함) 반복 알림 주기 |
| `workDays` | `[1,2,3,4,5]` | 알림을 띄울 요일 (0=일 … 6=토) |
| `workStart` / `workEnd` | 08:30 / 17:30 | 알림을 띄울 시간대 |
| `staleDays` | 5 | 이 일수 넘게 변화가 없으면 오래된 PR로 표시 |
| `draftStaleDays` | 10 | Draft를 오래된 PR로 표시하는 일수 |
| `notifyBots` | false | 봇이 만든 PR의 리뷰 요청도 세고 알릴지 |
| `showBarOnNews` | true | 알림이 올 때 숨겨 둔 작은 창을 다시 띄울지 |
| `autostart` | (없음) | 컴퓨터를 켤 때 자동으로 시작할지. 설정 화면에서 고르면 적힙니다 |
| `theme` | "system" | 화면 색. `system`(OS를 따름), `light`, `dark` |
| `hideTo` | "tray" | 작은 창의 –를 눌렀을 때 가는 곳. `tray`(트레이로 숨김), `taskbar`(작업표시줄로 최소화) |

기본값은 설정 파일이 없거나 그 항목이 빠져 있을 때만 쓰입니다. 앱을 업데이트해도 이미 적힌 값은 바뀌지 않습니다.

`hideTo`가 `taskbar`일 때 창을 작업표시줄에서도 치우려면 트레이 아이콘을 누르거나 작업표시줄 아이콘을 닫습니다. 앱은 트레이에 남습니다.

## 환경 변수

| 환경 변수 | 동작 |
|---|---|
| `PR_NUDGE_DIR` | 설정과 상태 파일을 이 폴더에 둡니다 |
| `PR_NUDGE_GH` | GitHub CLI의 경로를 직접 지정합니다 |
| `PR_NUDGE_NO_GH` | GitHub CLI 로그인을 무시하고 앱 로그인만 씁니다 |

## 실행 인자

| 실행 인자 | 동작 |
|---|---|
| (없음) | 트레이에서 실행 |
| `--autostart` | 자동 실행이 붙이는 표시. 첫 설정이 안 끝났어도 설정 화면 대신 작은 창으로 시작 |
| `--settings` | 설정 화면을 연 채로 실행 |
| `--once` | 한 번 조회해 표준 출력에 요약을 쓰고 종료 |
