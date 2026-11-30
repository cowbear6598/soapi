# soapi

輕量、本地優先的 API client。Tauri 2 + Rust 核心 + Svelte 前端，只有深色主題。

- 沒有帳號、沒有雲端同步、沒有 telemetry，唯一的對外連線是你自己發的請求。
- Collection 是一般資料夾，一個請求一個 `.toml` 檔，可以直接進 git 和團隊共用。
- 機密變數（token、密碼）只存在作業系統的 keychain，檔案裡只留名字。
- Cookie 只存在記憶體，關掉 app、切換 collection 或按 Clear cookies 就清掉。
- 可匯入、匯出 Postman Collection v2.1 和 Postman 環境的 JSON。匯出的環境不含 secret 的值。

## 開發

需要 Rust（rustup）、Node 24+、pnpm。

```sh
pnpm install
pnpm dev          # 開發模式啟動
pnpm build        # 打包成安裝檔
cargo test        # 核心測試
pnpm --dir ui check
```

## 結構

```
crates/soapi-core/  讀寫 collection、變數替換、發請求（不依賴 Tauri）
src-tauri/          Tauri 殼：IPC commands、keychain
ui/                 Svelte 前端
examples/demo/      示範 collection（打 httpbin.org）
```

## Collection 格式

```
my-api/
├── soapi.toml
├── environments/
│   └── dev.toml
└── users/
    └── create user.toml
```

```toml
# users/create user.toml
method = "POST"
url = "{{base_url}}/users"

[headers]
X-Trace = "1"

[auth]
type = "bearer"        # 或 "basic"（username、password）
token = "{{token}}"

[body]
type = "json"          # 或 "text"（content）、"form"（[body.fields]）
content = '''
{ "name": "soap" }
'''
```

```toml
# environments/dev.toml
secrets = ["token"]    # 值在 keychain，不在這個檔案

[vars]
base_url = "http://localhost:3000"
```

## 快捷鍵

- `⌘↵` / `Ctrl+Enter`：送出
- `⌘S` / `Ctrl+S`：儲存
