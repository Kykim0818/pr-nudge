# 시험판: 알림 클릭 → PR 열기

pr-nudge를 Tauri로 옮기기 전에, **알림을 클릭했을 때 앱이 그 사실을 알고 브라우저를 열 수 있는지**만 Windows와 macOS에서 확인하는 최소 앱입니다. 트레이 아이콘, 알림 전송, 클릭 감지, 브라우저 열기만 들어 있습니다.

## 확인 방법

1. 앱을 실행하고 **알림 권한 확인**을 누릅니다. macOS는 허용을 선택합니다.
2. **시험 알림 보내기**를 누릅니다.
3. 알림이 화면에 떠 있는 동안 클릭합니다.
4. 창의 로그에 "클릭 감지됨"이 찍히고 브라우저에서 저장소가 열리면 성공입니다.

추가로 볼 것:

- 트레이(메뉴 막대) 아이콘이 보이는지, 메뉴의 "시험 알림 보내기"가 동작하는지
- 알림이 사라져 알림 센터로 들어간 뒤에 클릭하면 어떻게 되는지

## Windows

```powershell
npm install
```

```powershell
npx tauri build --bundles nsis
```

`src-tauri\target\release\bundle\nsis\`에 설치 파일이 만들어집니다. 알림의 앱 이름과 아이콘은 설치한 뒤에만 제대로 나옵니다. `target\release\pr-nudge-spike.exe`를 직접 실행하면 알림이 PowerShell 이름으로 뜹니다.

## macOS

Actions 탭에서 `spike-macos` 워크플로를 수동 실행하면 `.dmg`가 아티팩트로 올라옵니다. 서명하지 않은 앱이라 내려받은 뒤 한 번 격리 속성을 지워야 실행됩니다.

```sh
xattr -cr /Applications/pr-nudge-spike.app
```

## 알려진 제약 (플러그인 문서 기준)

- Windows: 알림이 화면에 떠 있을 때의 클릭만 전달됩니다. 알림 센터로 들어간 뒤의 클릭은 전달되지 않습니다.
- macOS: 클릭 감지는 옛 알림 API 위에서 동작합니다. 최신 macOS에서 실제로 되는지가 이 시험판으로 확인할 내용입니다.
