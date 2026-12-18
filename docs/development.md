# 개발

## 직접 빌드

Rust와 Node.js가 필요합니다. Windows는 Visual Studio Build Tools(C++)도 필요합니다.

```sh
npm install
```

개발 중에는 이렇게 실행합니다.

```sh
npx tauri dev
```

테스트는 이렇게 돌립니다.

```sh
cargo test --manifest-path src-tauri/Cargo.toml
```

설치 파일은 이렇게 만듭니다. 결과물은 `src-tauri/target/release/bundle/` 아래에 생깁니다.

```sh
npx tauri build
```

빌드는 업데이트 파일에 서명하므로 환경 변수 `TAURI_SIGNING_PRIVATE_KEY`가 있어야 합니다. 아래 "포크에서 릴리스 만들기"의 키를 쓰세요.

## 포크에서 릴리스 만들기

업데이트 파일은 서명되고, 앱은 `tauri.conf.json`에 적힌 공개 키로 서명을 확인합니다. 포크에서는 자신의 키로 바꿔야 합니다.

1. `npx tauri signer generate`로 키 쌍을 만듭니다.
2. 공개 키를 `src-tauri/tauri.conf.json`의 `plugins.updater.pubkey`에 넣고, `endpoints`를 자신의 저장소 주소로 바꿉니다.
3. 비밀 키를 저장소 비밀값 `TAURI_SIGNING_PRIVATE_KEY`로 등록합니다.

| 워크플로 | 언제 돌아가나 | 결과 |
|---|---|---|
| `build` | Actions 탭에서 수동 실행 | Windows 설치 파일(`.exe`)과 macOS 디스크 이미지(`.dmg`)가 아티팩트로 올라옴 |
| `release` | 버전 태그(`v1.2.3`)를 푸시 | 두 OS의 설치 파일과 업데이트 정보(`latest.json`)가 초안 릴리스에 올라옴 |

초안 릴리스를 공개하면 설치된 앱들이 그 버전을 새 버전으로 알아봅니다. 태그의 버전은 `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json`의 버전과 같아야 합니다.

## 소스 구조

| 경로 | 내용 |
|---|---|
| `src-tauri/src/model.rs` | PR 모델과 "누구 차례" 분류, 확인할 PR 판정 |
| `src-tauri/src/auth.rs` | 로그인과 토큰 보관 |
| `src-tauri/src/github.rs` | GitHub 조회 |
| `src-tauri/src/engine.rs` | 주기 조회와 알림 규칙 |
| `src-tauri/src/config.rs` | 설정 파일 읽기와 쓰기 |
| `src-tauri/src/main.rs` | 트레이, 알림, 창, 화면에 넘기는 데이터 |
| `src-tauri/src/update.rs` | 새 버전 확인과 설치 |
| `ui/` | 작은 창, 전체 보기, 설정 화면 (빌드 단계 없는 HTML/CSS/JS) |

설정 파일 항목, 환경 변수, 실행 인자는 [configuration.md](configuration.md)에 있습니다.

## 동작 방식

- 1분마다 GitHub 알림함에 변화가 있는지만 조건부 요청으로 확인합니다. 변화가 없으면 GitHub 호출 한도를 쓰지 않습니다.
- 변화가 있거나 `refreshMinutes`가 지나면 저장소당 요청 1회로 PR 상태를 읽습니다.
- 호출 한도가 500 아래로 내려가면 전체 갱신 주기를 4배로 늘립니다.
- 조회와 알림은 Rust 백그라운드 스레드가 맡습니다. 전체 보기와 설정 창은 열 때만 만들고 닫으면 없앱니다.
- 새 버전 확인은 GitHub 릴리스의 `latest.json`을 읽습니다. 앱이 켜지고 30초 뒤, 그 뒤 6시간마다, 그리고 작은 창을 띄우거나 설정을 열 때 마지막 확인에서 5분이 지났으면 확인합니다.
