# Hướng dẫn cài đặt và vận hành LaraNAS

Tài liệu này đi từ máy trống đến một bản LaraNAS chạy được, rồi quy trình phát triển hằng ngày:
cài local (Windows có mục riêng), chạy bằng Docker, đưa lên server, chuẩn bị môi trường test và xử
lý sự cố thường gặp.
Tổng quan tính năng nằm ở [README](../README.md). Phần lớn biến môi trường được chú giải trong
[`.env.example`](../.env.example); các biến chưa có trong file đó (`DASHBOARD_DISK_PATH`,
`DB_PASSWORD`, `SEARCH_CONTENT_INDEX`, `DISKS_MAX_LOCAL_MOUNT_ROOT`) được nêu ở chỗ cần dùng trong
tài liệu này.

Mục lục

- [Một bản LaraNAS gồm những tiến trình nào](#một-bản-laranas-gồm-những-tiến-trình-nào)
- [Yêu cầu](#yêu-cầu)
- [Cài đặt local](#cài-đặt-local)
- [Cài đặt trên Windows](#cài-đặt-trên-windows)
- [Phát triển hằng ngày](#phát-triển-hằng-ngày)
- [Môi trường test](#môi-trường-test)
- [Lưu trữ](#lưu-trữ)
- [Chạy bằng Docker](#chạy-bằng-docker)
- [Đưa lên server](#đưa-lên-server)
- [Các lệnh hữu ích](#các-lệnh-hữu-ích)
- [Xử lý sự cố](#xử-lý-sự-cố)

## Một bản LaraNAS gồm những tiến trình nào

Cả ba tiến trình dưới đây là cùng một binary; khi phát triển, đó là `cargo run -- <lệnh>`.

| Tiến trình | Lệnh | Việc |
| --- | --- | --- |
| Server | `cargo run` (tức `serve`) | Nhận HTTP tại `http://127.0.0.1:8000` |
| Queue worker | `cargo run -- queue:work` | Chạy job nền: tạo thumbnail, đánh chỉ mục nội dung, chuyển tệp giữa các ổ đĩa, và mọi job do scheduler đẩy vào hàng đợi |
| Scheduler | `cargo run -- schedule:work` (dev) hoặc cron gọi `schedule:run` mỗi phút (server) | Đẩy các tác vụ định kỳ vào hàng đợi |

Thiếu worker: ảnh upload xong không có thumbnail, tệp văn bản không được đánh chỉ mục.
Thiếu scheduler: không dọn thùng rác, không hết hạn phiên upload, không kiểm tra ổ đĩa, không đồng bộ
ổ từ xa, không dọn chunk; và trang `/admin/health` báo lỗi, vì health kiểm tra nhịp của cả scheduler
lẫn worker mỗi phút.

Lịch trình hiện có (`cargo run -- schedule:list -v`, giờ UTC):

| Tác vụ | Nhịp |
| --- | --- |
| `DiskHealthCheckJob` | mỗi 5 phút |
| `RemoteSyncJob` (đẩy ghi chờ lên ổ SFTP, WebDAV, FTP) | mỗi phút |
| `UploadSessionExpiryJob` | mỗi giờ |
| `TrashPurgeJob` (xóa vĩnh viễn mục trong thùng rác quá hạn) | mỗi ngày, 00:00 |
| `ChunkGcJob` / `ChunkTierJob` | mỗi ngày, 02:30 / 03:30 |
| `ChunkReconcileJob` | mỗi tuần (chủ nhật, 00:00) |
| `health:check`, `health:schedule-check-heartbeat`, `health:queue-check-heartbeat` | mỗi phút |
| `suspicious-login:prune` | mỗi ngày, 00:00 |

Scheduler không bù lại các phút bị lỡ khi tiến trình không chạy.

## Yêu cầu

| Công cụ | Phiên bản | Dùng để |
| --- | --- | --- |
| Rust | 1.99+ (`rust-version` trong `Cargo.toml`) | build server |
| Bun | 1.5 (CI dùng `1.5.0`) | cài và build frontend, chạy test frontend |
| Node | 22.18+ (nhánh 22), 24.11+ (nhánh 24) hoặc 26+, theo `engines` trong `package.json` | chỉ cần cho `bun run dev` (`nodemon`, `concurrently` là chương trình Node) |
| PostgreSQL | CI chạy 19; dev đã chạy 16 và 17 | database |
| Redis | 7+ | tùy chọn |
| S3 tương thích (MinIO, RustFS, …) | — | tùy chọn, khi dùng disk S3 |
| Docker + Compose | — | tùy chọn, chạy bằng container |
| [Laravel CLI](https://laravel.com/rust/docs/installation#installing-the-laravel-cli) | — | tùy chọn, `laravel dev` và `laravel <lệnh>` thay cho `bun run dev` và `cargo run --` |
| `optipng`, `pngquant` | — | tùy chọn, tối ưu thumbnail PNG |

`cargo` và `bun` phải có trên `PATH`. Lần build đầu tiên biên dịch hàng trăm crate nên lâu; các lần
sau nhanh nhờ cache.

## Cài đặt local

Trên Windows, cách cài Rust, PostgreSQL, Bun và những chỗ cần làm khác (tạo database, build, chạy
test) nằm ở [Cài đặt trên Windows](#cài-đặt-trên-windows).

### 1. Clone và cài dependency

```bash
git clone https://github.com/TanNhatCMS/laranas.git
cd laranas
bun install
```

`bun install` đồng thời bật pre-commit hook (`.githooks/pre-commit`), xem
[Phát triển hằng ngày](#phát-triển-hằng-ngày).

### 2. Tạo database

Chạy bằng tài khoản superuser của PostgreSQL, qua công cụ bất kỳ (`psql`, pgAdmin, …):

```sql
CREATE ROLE laranas LOGIN PASSWORD '<mật-khẩu>' CREATEDB;
CREATE DATABASE laranas      OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
CREATE DATABASE laranas_test OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
```

- `CREATEDB`: `cargo test` tạo các bản sao database (`laranas_test_1`, `laranas_test_2`, …) cho từng
  test chạy song song; `migrate` cũng cần quyền này để tự tạo database còn thiếu.
- `ENCODING 'UTF8'`: tên tệp và thư mục có tiếng Việt. Trên cluster mặc định không phải UTF8 (ví dụ
  FlyEnv trên Windows khởi tạo `WIN1252`), thêm `LC_COLLATE 'C' LC_CTYPE 'C'` vào lệnh tạo.
- `laranas_test` là database cho `cargo test`; các bản sao của test được đặt theo tên nó (xem
  [Môi trường test](#môi-trường-test)).

Nếu `DATABASE_URL` trỏ qua PgBouncer (connection pooler ở chế độ transaction), thêm
`?statement_cache_capacity=0` vào URL.

### 3. Tạo `.env`

```bash
cp .env.example .env
```

Các biến phải có trước lần chạy đầu tiên:

| Biến | Ghi chú |
| --- | --- |
| `APP_URL` | Origin http(s) tuyệt đối, ví dụ `http://localhost:8000` (`.env.example` đã đặt sẵn). Dùng để dựng link có chữ ký và làm gốc cho redirect; khi `APP_ENV=production` server chỉ nhận request cho host này (và subdomain của nó). |
| `APP_KEY` | Khóa mã hóa cookie và session; framework cũng dùng nó để ký link xem tệp (`/view`). Sinh bằng `cargo run -- key:generate` (ghi vào `.env`) hoặc `openssl rand -base64 32` rồi thêm tiền tố `base64:`. |
| `DATABASE_URL` | `postgres://laranas:<mật-khẩu>@127.0.0.1:5432/laranas` |
| `JWT_SECRET` | ≥ 32 ký tự: `openssl rand -hex 32`. Thiếu hoặc quá ngắn thì app không khởi động, kể cả cho lệnh console. |
| `URL_SIGNER_KEY` | ≥ 32 ký tự: `openssl rand -hex 32`. Chỉ dùng cho module `url_signing` (link xem lại đăng nhập trong mail cảnh báo); không dùng chung với `APP_KEY` hay `JWT_SECRET`. |
| `SEED_ADMIN_PASSWORD` | Mật khẩu của user `admin` đầu tiên; bắt buộc khi chạy lệnh seed ở bước 5 (không cần khi khởi động). |

`APP_ENV` mặc định là `production` khi không đặt (production hỏi xác nhận trước khi chạy `migrate`);
`.env.example` đặt `local`.

Đặt `JWT_SECRET`, `URL_SIGNER_KEY` và `APP_URL` trước, rồi mới chạy `cargo run -- key:generate`,
vì lệnh nào cũng phải khởi động app với đủ ba biến này.

`.env` được nạp vào môi trường của tiến trình ngay trước khi app khởi động, nên các biến như
`SEED_ADMIN_PASSWORD` hay `AWS_*` đặt trong `.env` là đủ, không cần thêm tiền tố trước lệnh.
Quy tắc nạp:

- Biến đã có trong môi trường của shell (hoặc của process manager) thắng `.env`.
- Giá trị có khoảng trắng thì bọc trong nháy kép; giá trị có `$` thì bọc trong nháy đơn; `${TEN}` tham
  chiếu biến khác.
- Một dòng sai cú pháp làm cả file không nạp được; thông báo nêu số dòng và tên biến.
- Trên Windows nên viết đường dẫn dạng `C:/duong/dan` (dùng `/`), không dùng `\`.

Các nhóm biến tùy chọn còn lại: `REDIS_URL`, `AWS_*` (disk S3), `DISK_SOURCES` (nguồn ổ đĩa),
`HEALTH_*`, `CSP_*`, `MAIL_*`, `AI_*` (AI SDK, chưa có tính năng nào dùng) có chú giải trong [`.env.example`](../.env.example);
`SEARCH_CONTENT_INDEX` và `DASHBOARD_DISK_PATH` được nêu ở mục [Lưu trữ](#lưu-trữ).

### 4. Build frontend

```bash
bun run build
```

Kết quả nằm ở `public/build/`. Cần build ít nhất một lần kể cả khi chỉ chạy `cargo test`, vì các test
CSP render trang Inertia và kiểm tra tag Vite.

### 5. Migrate và seed

```bash
cargo run -- migrate
cargo run -- laranas:db-seed          # role admin + user admin + thư mục gốc `Home`
cargo run -- laranas:db-seed --demo   # chỉ dành cho dev: thêm `Demo 1`…`Demo 10` + user1/2/3
```

- Database trong `DATABASE_URL` chưa tồn tại: `migrate` hỏi có tạo không. `--force` bỏ qua câu hỏi
  (cả câu hỏi này và câu hỏi xác nhận khi `APP_ENV=production`). Database tạo theo cách này dùng
  encoding mặc định của server.
- `laranas:db-seed` cần `SEED_ADMIN_PASSWORD`; với `--demo` cần thêm `SEED_DEMO_PASSWORD`, mật khẩu
  chung của `user1`/`user2`/`user3`.
- Ba user demo lần lượt có vai trò `Folder.2.admin` / `Folder.3.editor` / `Folder.4.viewer`.
- Username admin đổi bằng `SEED_ADMIN_USERNAME` (mặc định `admin`).
- Seed là idempotent: chạy lại không đổi số lượng, không đổi mật khẩu user đã tồn tại. App chưa có
  lệnh đặt lại mật khẩu riêng.
- `laranas:seed-admin` làm đúng phần base của `laranas:db-seed`.

### 6. Chạy

```bash
bun run dev
```

`bun run dev` (cần Node) chạy server, queue worker và Vite dev server, có hot reload. Scheduler không
nằm trong `bun run dev`: mở terminal thứ hai chạy `cargo run -- schedule:work`. Chạy từng tiến trình
riêng, hoặc không có Node: xem [Phát triển hằng ngày](#phát-triển-hằng-ngày).

Kiểm tra:

- Mở `http://127.0.0.1:8000/login` và đăng nhập bằng tài khoản admin đã seed.
- `curl http://127.0.0.1:8000/up` trả `200` khi app đã khởi động xong.
- `GET /health` trả trạng thái health (chỉ trạng thái); `GET /health/json` cần header
  `X-Secret-Token` bằng `HEALTH_SECRET_TOKEN` (để trống thì luôn `403`).

Server mặc định chỉ lắng nghe loopback. Muốn nhận kết nối từ máy khác thì đặt `SERVER_HOST=0.0.0.0`
và `SERVER_PORT` (Docker image đã đặt sẵn `SERVER_HOST`).

### Tổng hợp các bước

```sql
CREATE ROLE laranas LOGIN PASSWORD '<mật-khẩu>' CREATEDB;
CREATE DATABASE laranas      OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
CREATE DATABASE laranas_test OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
```

```bash
git clone https://github.com/TanNhatCMS/laranas.git && cd laranas
bun install
cp .env.example .env        # điền DATABASE_URL, JWT_SECRET, URL_SIGNER_KEY, SEED_ADMIN_PASSWORD, SEED_DEMO_PASSWORD
cargo run -- key:generate   # ghi APP_KEY vào .env
bun run build               # cần cho cargo test và khi chạy tay; bun run dev thì không cần
cargo run -- migrate
cargo run -- laranas:db-seed --demo
bun run dev                 # cần Node; thêm `cargo run -- schedule:work` ở terminal khác
```

Chạy `cargo test` cần `.env.testing`; nên tạo ngay khi setup (xem
[Môi trường test](#môi-trường-test)).

## Cài đặt trên Windows

Các bước của [Cài đặt local](#cài-đặt-local) áp dụng được trên Windows. Mục này nêu cách cài công cụ
và những chỗ cần làm khác: tạo database, build và chạy test. Cài theo thứ tự trong bảng (Git trước,
vì bước 1 cần `git`):

| Công cụ | Cài qua | Dùng để |
| --- | --- | --- |
| [Git for Windows](https://git-scm.com/install/windows) | trình cài của Git | `git`, và Git Bash để chạy các lệnh trong tài liệu này |
| Rust | [rustup](https://rustup.rs) | `cargo`, `rustc` |
| Visual Studio Build Tools | xem mục Rust bên dưới | linker cho toolchain Rust |
| PostgreSQL, Bun | [FlyEnv](https://flyenv.com/download) | database; cài dependency và build frontend |
| Redis, RustFS, Node.js (tùy chọn) | FlyEnv | Redis cho cache và queue; RustFS làm disk S3; Node chỉ cần cho `bun run dev` |
| Docker (tùy chọn) | Docker Desktop | chạy bằng container ([Chạy bằng Docker](#chạy-bằng-docker)) |

Chạy các lệnh trong tài liệu này bằng **Git Bash**: script pre-commit của repo là script `sh`, và
`openssl` dùng để sinh khóa ở bước 3 có sẵn trong Git Bash. Quy ước đường dẫn: `C:\…` là đường dẫn
Windows, gõ trong PowerShell; `/c/…` là cùng đường dẫn đó trong Git Bash; trong `.env` luôn viết
`C:/…`.

### Rust: cài qua rustup

Tải và chạy `rustup-init.exe` từ [rustup.rs](https://rustup.rs), rồi làm theo hướng dẫn trên màn
hình. Mặc định là toolchain `stable-x86_64-pc-windows-msvc`; `cargo`, `rustc`, `rustup` nằm ở
`%USERPROFILE%\.cargo\bin`, và rustup tự thêm thư mục này vào `PATH`. Mở lại terminal nếu
`rustc --version` chưa chạy. Cập nhật Rust bằng `rustup update`.

Toolchain này cần linker của Visual Studio. Chưa có Visual Studio thì `rustup-init` đề nghị cài hộ;
cài tay thì chọn workload *Desktop development with C++* (Visual Studio hoặc Build Tools; lệnh
WinGet ghi ở [MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html)).
Cargo báo không tìm thấy `link.exe` nghĩa là còn thiếu phần này.

### PostgreSQL, Bun, Redis: cài qua FlyEnv

[FlyEnv](https://flyenv.com) là môi trường phát triển cục bộ mã nguồn mở cho Windows, macOS và
Linux. Nó cài và chạy các service thẳng trên máy, không qua container. Tải bản Windows Installer ở
[flyenv.com/download](https://flyenv.com/download) (bản Portable giải nén là chạy cũng được). Lần
chạy đầu, FlyEnv cài một chương trình helper để quản lý service và `PATH`; bước này thất bại thì
chạy FlyEnv với quyền Administrator. Tên nút dưới đây lấy theo
[Quick Start](https://flyenv.com/guide/getting-started) của FlyEnv.

Trong mỗi module: tab **Version Manager** để cài một phiên bản (chọn rồi bấm **Install**), tab
**Service** để bấm **Start**, và nút **Set to System Path** để đưa chương trình của phiên bản đó vào
`PATH` (mở lại terminal sau khi đặt). LaraNAS cần:

- **PostgreSQL**: cài một phiên bản bất kỳ (CI dùng 19; ví dụ ở mục Tạo database dùng 17.11) rồi bấm
  **Start**; server nghe ở cổng 5432.
- **Bun**: cài 1.5 rồi bấm **Set to System Path** và chọn phiên bản đó, để lệnh `bun` trỏ tới bản
  này. Bun không chạy nền nên không cần Start.
- **Redis** (tùy chọn): cài rồi bấm **Start**. Nghe ở `127.0.0.1:6379`, không mật khẩu. LaraNAS không
  bắt buộc Redis: để trống `REDIS_URL` thì session, cache và queue dùng database.
- **Node.js** (chỉ khi dùng `bun run dev`): phiên bản theo bảng [Yêu cầu](#yêu-cầu).
- **RustFS** (khi dùng disk S3): API ở `http://127.0.0.1:9000`, giao diện quản lý ở
  `http://127.0.0.1:9001`. Tạo bucket `laranas` trong giao diện này rồi điền các biến `AWS_*` như
  mục [Disk S3](#disk-s3). Access key và secret key nằm trong `rustfs.conf` (tab **Config File** của
  module RustFS); file để trống thì RustFS dùng tài khoản mặc định của nó, `rustfsadmin` /
  `rustfsadmin`. Dùng RustFS làm disk mặc định thì widget dung lượng cần `DASHBOARD_DISK_PATH` trỏ
  tới thư mục dữ liệu của nó, ví dụ `C:/FlyEnv-Data/server/rustfs/data`.

Kiểm tra trong terminal mới: `cargo --version`, `bun --version`, và `node --version` nếu đã cài Node.

FlyEnv giữ mọi thứ trong thư mục `FlyEnv-Data` cạnh `FlyEnv.exe` (ví dụ `C:\FlyEnv-Data`):
`app\` chứa từng phiên bản (`app\postgresql-17.11\`, `app\bun\1.5.0\`), `server\` chứa dữ liệu và
cấu hình (`server\postgresql\`, `server\rustfs\data`).

### Tạo database

PostgreSQL do FlyEnv khởi tạo có superuser tên `root`, chưa có mật khẩu (xem
[tài khoản mặc định của FlyEnv](https://flyenv.com/guide/database-user-password)); bản cài EDB thì
superuser tên `postgres`. `psql` không có trong `PATH`: gọi bằng đường dẫn đầy đủ, số phiên bản theo
thư mục trong `C:\FlyEnv-Data\app`; hoặc bấm **pgAdmin 4** trong tab **Service** của module để mở
giao diện web:

```bash
"/c/FlyEnv-Data/app/postgresql-17.11/pgsql/bin/psql.exe" -h 127.0.0.1 -p 5432 -U root -d postgres
```

Rồi chạy:

```sql
CREATE ROLE laranas LOGIN PASSWORD '<mật-khẩu>' CREATEDB;
CREATE DATABASE laranas      OWNER laranas ENCODING 'UTF8' TEMPLATE template0 LC_COLLATE 'C' LC_CTYPE 'C';
CREATE DATABASE laranas_test OWNER laranas ENCODING 'UTF8' TEMPLATE template0 LC_COLLATE 'C' LC_CTYPE 'C';
```

Hai lệnh `CREATE DATABASE` có thêm `LC_COLLATE 'C' LC_CTYPE 'C'` so với bước 2. FlyEnv chạy
`initdb` theo locale của Windows, nên encoding mặc định của cluster thường không phải `UTF8` (máy
dùng để kiểm chứng mục này ra `WIN1252`; kiểm tra bằng `SHOW server_encoding;`); cluster đã là `UTF8`
thì hai tùy chọn đó vẫn vô hại. Hệ quả với `cargo test` — các bản sao database của test kế thừa
encoding và locale của cluster — ghi ở [Môi trường test](#môi-trường-test).

### Khác biệt khi build và chạy test

- **Build chậm.** Lần đầu `cargo test` phải link khoảng 200 binary test; trên máy 8 nhân, 32 GB RAM
  lần này mất khoảng 90 phút (với `-j 3`). `cargo test <tên>` vẫn build đủ mọi binary; chỉ build một
  test thì dùng `cargo test --test <tên-file-test>`. rustc hết bộ nhớ
  (`memory allocation of N bytes failed`) thì giới hạn số tiến trình biên dịch bằng `-j`, đặt trước
  `--`: `cargo test -j 3`, `cargo clippy --all-targets -j 3 -- -D warnings`.
- **Server đang chạy thì không build lại được.** Windows khóa file đang chạy, nên khi `laranas.exe`
  còn sống (server hoặc queue worker quên tắt) bước link thường fail với
  `linking with 'link.exe' failed` (`LNK1104`). Dừng server trước khi build. Tìm và dừng tiến trình
  sót trong PowerShell:

  ```powershell
  Get-Process laranas             # còn tiến trình laranas.exe nào không
  netstat -ano | findstr :8000    # tiến trình nào giữ cổng 8000; cột cuối là PID
  Stop-Process -Name laranas      # dừng mọi laranas.exe
  Stop-Process -Id <pid>          # hoặc dừng đúng tiến trình đang giữ cổng
  ```

- **File tạm của test.** Phần lớn test ghi vào `target/<tên-test>` của dự án; một số test khác ghi
  vào thư mục tạm của Windows (các thư mục con `laranas-*`). Muốn giữ ổ hệ thống sạch, trỏ `TMP` và
  `TEMP` sang ổ khác trước khi chạy test (có hiệu lực trong terminal hiện tại):

  ```bash
  mkdir -p /f/cache/laranas/tmp
  export TMP='F:\cache\laranas\tmp' TEMP='F:\cache\laranas\tmp'
  ```

  Giá trị của `TMP` và `TEMP` viết theo kiểu Windows (`F:\…`) vì rustc và test là chương trình
  Windows.

- **Stack của test.** Mỗi test chạy trong một thread có stack 2 MiB, và cùng một code ở build debug
  tốn stack trên Windows nhiều hơn trên Linux. Một test qua ở CI mà trên Windows báo
  `has overflowed its stack` thường do chuỗi gọi lồng nhau quá sâu trong request. Sửa trong code
  ứng dụng, kèm thay đổi làm chuỗi gọi sâu ra: chạy phần service sâu trên task riêng
  (`on_own_task` trong `src/http/handlers/common.rs`), như `uploads::complete` và các handler delta
  sync đang làm.
- **Git Bash và Docker.** Git Bash đổi đối số bắt đầu bằng `/` thành đường dẫn Windows; với lệnh
  `docker` có đối số dạng đó (`-v /app/storage`, `/bin/sh`) thêm `MSYS_NO_PATHCONV=1` trước lệnh.
  Docker Desktop có sẵn `host.docker.internal` nên không cần `extra_hosts` như trên Linux (xem
  [Chạy bằng Docker](#chạy-bằng-docker)).
- Cách khác: cài WSL2 và làm theo đúng các bước cho Linux; môi trường này gần với CI hơn.

## Phát triển hằng ngày

### Chạy và làm mới tự động

```bash
bun run dev
```

`bun run dev` chạy ba script sau cùng lúc qua `concurrently`. Cần Node (phiên bản xem bảng
[Yêu cầu](#yêu-cầu)) vì `nodemon` và `concurrently` là chương trình Node.

| Script | Chạy | Làm mới khi |
| --- | --- | --- |
| `bun run dev:server` | server, qua `nodemon` | đổi file trong `src/`, `database/migrations`, `database/schema`, `Cargo.toml`, `Cargo.lock` hoặc `.env`: build lại rồi khởi động lại |
| `bun run dev:queue` | queue worker, qua `nodemon` | như trên |
| `bun run dev:vite` | Vite dev server | đổi `resources/js`: hot reload; đổi `resources/views`: tải lại trang. View đổi có hiệu lực mà không cần khởi động lại server vì môi trường dev đặt `APP_DEBUG=true` |

Biết một lần build lại đang chạy: terminal của `dev:server` hoặc `dev:queue` in dòng restart của
`nodemon`, rồi output của `cargo run`; build xong thì tải lại trang. Terminal Vite in các bản cập
nhật hot reload.

- Script `dev:queue` dùng `--target-dir target/dev-queue`, nên bản build của worker nằm riêng với
  `target/debug` của server.
- Scheduler không có trong `bun run dev`: chạy `cargo run -- schedule:work` ở terminal khác (hậu quả
  khi thiếu nó xem ở [đầu tài liệu](#một-bản-laranas-gồm-những-tiến-trình-nào)).
- Đã cài Laravel CLI thì có thể dùng `laravel dev` thay `bun run dev` (cũng chạy server, queue worker
  và Vite, không có scheduler). `laravel <lệnh>` (ví dụ `laravel migrate`, `laravel route:list`) thay
  `cargo run -- <lệnh>`: CLI biên dịch rồi chạy lệnh, và chỉ in output biên dịch khi build lỗi.

Chạy thủ công, không cần Node — mỗi tiến trình một terminal:

```bash
cargo run
cargo run -- queue:work
cargo run -- schedule:work
```

Server đọc `public/build` nên cần `bun run build` trước, và build lại sau mỗi thay đổi frontend.

### Lệnh kiểm tra trước khi gửi pull request

```bash
cargo test
cargo fmt                                   # format lại file Rust
cargo clippy --all-targets -- -D warnings
bun run types:check
bun run check                               # báo lỗi lint và format frontend, không sửa
bun run check:fix                           # tự sửa lỗi lint và format frontend
```

- `cargo test` cần `.env.testing` và `bun run build` đã chạy (xem
  [Môi trường test](#môi-trường-test)). Chạy một nhóm test: `cargo test <tên>` (lọc theo tên test
  hoặc file test).
- Pre-commit hook (bật bởi `bun install`) đã chạy một phần trong lúc commit: `bun run check`;
  `cargo fmt --check` và `cargo clippy --all-targets -- -D warnings` khi stage file Rust;
  `tsc --noEmit` khi stage file TypeScript. Bỏ qua một lần bằng `git commit --no-verify`.
- CI chạy trọn bộ: job Rust (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, build
  asset frontend rồi `cargo test`); job Frontend (`bun install --frozen-lockfile`,
  `bun run types:check`, `bun run check`, `bun run build`).

### Quản lý artifact build và dung lượng ổ đĩa

Cargo biên dịch mọi dependency từ mã nguồn, nên artifact build của LaraNAS chiếm hàng GB. Phần lớn
dung lượng là các binary test: mỗi file test trong `tests/` là một binary riêng, link gần như toàn
bộ ứng dụng.

**Build dev đã được tinh gọn.** `Cargo.toml` đặt `[profile.dev] debug = "line-tables-only"` và
`[profile.dev.package."*"] debug = false`: dependency không mang debug symbol, còn panic và backtrace
của app vẫn có file và số dòng. Khi gắn debugger (`lldb`, `gdb`) vào tiến trình server mà cần xem
biến cục bộ, đổi tạm `debug = "line-tables-only"` thành `debug = true`. Cần xem cả biến trong code
của dependency thì đổi thêm `debug = false` của `[profile.dev.package."*"]` thành `debug = true`
(build chậm và nặng hơn nhiều). Xong việc thì đổi lại.

**Nơi chứa build.** Ứng dụng Laravel mặc định trỏ `build-dir` về một cache dùng chung
(`{cargo-cache-home}/build/laravel-rust`) cho mọi dự án trên máy. LaraNAS không làm vậy:
`.cargo/config.toml` của dự án để Cargo dùng mặc định, tức thư mục `target/` của dự án (đã gitignore),
nơi chứa cả dependency đã biên dịch lẫn artifact của dự án. Lý do: giá trị ghi trong `config.toml`
có quyền cao nhất nên không override được từ file cấu hình cá nhân, và một build dir dùng chung cho
nhiều dự án từng khiến các lần build ghi đè lẫn trạng thái incremental.

**Chuyển build sang ổ khác.** `.cargo/config.toml` có dòng `include` nạp thêm
`.cargo/config.local.toml` khi file này tồn tại (đã gitignore). Tạo file đó và đặt `build-dir`:

```toml
[build]
build-dir = "F:/cache/laranas/build"
```

Cargo tự tạo thư mục đích. Chỉ artifact trung gian chuyển đi: binary cuối vẫn nằm trong `target/`
của dự án (`target/debug`, `target/release`, `target/dev-queue`), và dữ liệu tạm của test
(`target/<tên-test>`) cũng ở đó. Giữ `build-dir` riêng cho từng dự án.

**Dọn dẹp.** Xem trước bằng `--dry-run` trước khi xóa thật (con số tổng dung lượng in ra chỉ mang
tính tham khảo):

```bash
cargo clean --dry-run     # xem trước sẽ xóa gì
cargo clean --workspace   # chỉ artifact của các crate trong workspace (gồm binary test), giữ dependency đã biên dịch
cargo clean --release     # chỉ build release, nếu đã chạy cargo build --release ở máy dev
cargo clean               # mọi thứ, gồm cả dependency đã biên dịch
```

- Chưa đặt `build-dir`: mọi thứ nằm trong `target/`, nên `cargo clean` xóa cả thư mục này, gồm
  `target/dev-queue` và dữ liệu tạm của test (`target/<tên-test>`).
- Đã đặt `build-dir` trong `config.local.toml`: `cargo clean` không cờ xóa cả thư mục đó, nên lần
  build sau biên dịch lại toàn bộ dependency. Mọi biến thể `cargo clean`, kể cả khi chạy kèm
  `--target-dir`, đều tác động tới `build-dir`; còn `target/dev-queue` và `target/<tên-test>` không
  theo `build-dir` — xóa tay khi cần.

**Giữ cache gọn.**

- Sau `rustup update`, chạy `cargo clean` một lần: artifact của toolchain cũ không còn dùng.
- Gỡ toolchain không dùng: `rustup toolchain list`, rồi `rustup toolchain remove <tên>`.
- Tránh build release ở máy dev khi không cần (ví dụ chỉ để thử chạy): build release là một bản biên
  dịch riêng của toàn bộ dependency, chiếm thêm nhiều GB. Khi triển khai, build release ở nơi tạo
  artifact triển khai — CI, image Docker, hoặc chính máy dev (xem [Đưa lên server](#đưa-lên-server)).
- Khi ổ đầy, kiểm tra `target/`, thư mục `build-dir` (nếu đã đặt) và `~/.cargo/registry` (mã nguồn
  crate đã tải về).

### Làm việc với AI agent

- `AGENTS.md` ở gốc dự án là chỉ dẫn cho coding agent: bố cục, quy ước, lệnh kiểm tra.
  `CLAUDE.md` chỉ chứa dòng `@AGENTS.md` (cú pháp nhập nội dung của file khác, mà các công cụ agent
  hiểu), để công cụ đọc file nào cũng thấy cùng một nội dung.
- `.agents/skills/` chứa tám skill, agent nạp khi làm việc với vùng tương ứng:
  `writing-laravel-rust-apps`, `database-and-models`, `validation-and-input`,
  `auth-and-authorization`, `queues-and-workflows`, `testing-laravel-rust-apps`,
  `inertia-frontend`, `upgrading-laravel-rust`.
- Tài liệu framework đúng phiên bản: crate `laravel-rust` đi kèm toàn bộ hướng dẫn Markdown. In đường
  dẫn tới thư mục docs đang cài bằng

  ```bash
  node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs   # bun chạy được thay node
  ```

  rồi mở `<docs>/documentation.md`. Tra tài liệu này trước khi dùng API của framework; API đoán theo
  Laravel PHP hoặc phiên bản khác dễ sai.
- Repo có GitHub Action cho `@claude`: nhắc `@claude` trong comment của issue hoặc pull request để
  giao việc; chạy thủ công bằng `gh workflow run claude.yml -f prompt=...`.

## Môi trường test

`cargo test` đọc `.env.testing` khi file này tồn tại, và đọc `.env` khi không. Tạo `.env.testing`
(đã gitignore) ngay khi setup:

```ini
DATABASE_URL=postgres://laranas:<mật-khẩu>@127.0.0.1:5432/laranas_test
JWT_SECRET=<chuỗi tùy ý, dài ít nhất 32 ký tự, chỉ dùng cho test>
FILESYSTEM_DISK=local
```

- Thiếu `.env.testing`, test chạy với `.env` của dev: upload trong test ghi thẳng vào bucket S3
  thật (khi `FILESYSTEM_DISK=s3`), và các bản sao database mang tên DB dev (`laranas_1`, …).
- Framework tạo bản sao đánh số của database test (`laranas_test_1`, …) cho từng test, nên role cần
  `CREATEDB` và database trong `DATABASE_URL` không bị ghi. Bản sao giữ nguyên giữa các lần chạy và
  được dựng lại khi code (kể cả migration) đổi.
- Bản sao được tạo bằng `CREATE DATABASE` nên dùng encoding và locale mặc định của cluster, không kế
  thừa từ `laranas_test`. Trên cluster không phải UTF8, test nào lưu chữ tiếng Việt sẽ báo lỗi encoding.
  Khi đó chỉ khắc phục được ở phía cluster: dùng cluster được khởi tạo với UTF8 ngay từ đầu
  (`initdb -E UTF8` — chỉ dành cho cluster mới, khởi tạo lại cluster đang có sẽ mất dữ liệu), hoặc
  nhờ người quản trị PostgreSQL tạo lại `template1` từ `template0` với `ENCODING 'UTF8'` và locale
  phù hợp (`LC_COLLATE`, `LC_CTYPE`).
- Tệp và disk local dùng trong test nằm ở `target/<tên-test>` của dự án, ở thư mục tạm của hệ
  điều hành (các thư mục con `laranas-*`; trên Windows là `%TEMP%`), và một số test ghi vào chính
  `storage/app/private` của dự án.
- `src/testing.rs` ép `QUEUE_CONNECTION=sync`, `CACHE_STORE=memory`, `CSP_ENABLED=false` và đặt sẵn
  `APP_URL`, `URL_SIGNER_KEY`. Thứ tự ưu tiên: biến trong shell > các biến `src/testing.rs` ghi đè >
  `.env.testing`.

Chạy:

```bash
cargo test                      # toàn bộ (cần `bun run build` đã chạy ít nhất một lần)
cargo test --test unit          # test unit của `src/`
cargo test login                # lọc theo tên
bun run test                    # test frontend (Vitest qua runner Vite Plus, source ở tests/js)
bun run test:e2e                # Playwright: tự `cargo run` nếu chưa có app ở cổng 8000
```

`E2E_BASE_URL` đổi địa chỉ app cho Playwright; `E2E_NO_SERVER=1` để không tự khởi động server.

## Lưu trữ

### Disk local

`FILESYSTEM_DISK=local` (mặc định): tệp nằm trong `storage/app/private`. Khi chạy bằng container,
thư mục này mất khi container được tạo lại, nên phải mount volume hoặc dùng disk S3.

### Disk S3

App không tự tạo bucket. Tạo bucket trước (ví dụ `laranas`), rồi đặt trong `.env`:

```ini
FILESYSTEM_DISK=s3
AWS_ENDPOINT=http://127.0.0.1:9000
AWS_BUCKET=laranas
AWS_ACCESS_KEY_ID=<key>
AWS_SECRET_ACCESS_KEY=<secret>
AWS_DEFAULT_REGION=us-east-1
AWS_USE_PATH_STYLE_ENDPOINT=true
```

`AWS_ENDPOINT` chỉ cần với S3 tương thích (MinIO, RustFS); để trống thì dùng S3 của AWS. Dòng
`Default_Disk` trong bảng `storage_disks` được đồng bộ lại với `FILESYSTEM_DISK` ở mỗi lần khởi
động, nên đổi từ `local` sang `s3` không cần seed lại.

Nếu trình duyệt tải tệp từ một origin S3 khác với origin của app (URL presigned), phải thêm nguồn đó
vào chính sách CSP: hằng số `EXTRA_SOURCES` (không phải biến môi trường) trong
`src/modules/csp/service.rs`, các directive `media-src`, `frame-src`, `connect-src`.

### Dung lượng trên dashboard

Widget dung lượng của dashboard đo thư mục `storage/app/private` (disk `local` mặc định). Khi dữ
liệu của disk mặc định nằm ở một thư mục khác (ví dụ `/mnt/nas`), đặt `DASHBOARD_DISK_PATH` trỏ tới
thư mục đó. Biến này chỉ đổi chỗ đo, không chuyển dữ liệu: disk mặc định luôn đọc và ghi ở
`storage/app/private`. Các ổ thêm qua `/admin/disks` được đo tại `mount_path` của từng ổ, không cần
biến này.

### Thêm ổ đĩa

Trang `/admin/disks` (role admin) quản lý nhiều ổ đĩa: thêm, đặt ổ mặc định, phân tầng `hot`/`cold`,
quy tắc đặt tệp (placement rules), chuyển tệp giữa các ổ, quét lại và tình trạng sức khỏe.

- Nguồn ổ đĩa do hệ thống khai báo qua `DISK_SOURCES` (một mảng JSON trên một dòng, xem ví dụ trong
  [`.env.example`](../.env.example)); khóa bí mật chỉ nằm trong biến này, không nhập trên giao diện.
  Các `kind`: `local`, `amazon_s3`, `s3_compatible`, `r2`, `idrive_e2`, `minio`, `rustfs`, `sftp`,
  `webdav`, `ftp`.
- **Ổ cache cho ổ từ xa** (`sftp`, `webdav`, `ftp`) là disk local riêng, không phụ thuộc
  `FILESYSTEM_DISK`: thư mục `REMOTE_CACHE_PATH` (bỏ trống = `storage/app/remote-cache`), giới hạn
  `REMOTE_CACHE_QUOTA_MB` (MiB, `0` = không giới hạn). Nên đặt trên SSD còn nhiều chỗ. Ổ local có vai trò
  `cache` thêm ở `/admin/disks` được ưu tiên hơn. App và queue worker phải thấy cùng một thư mục (chạy
  container thì mount chung một volume), vì tệp vừa tải lên nằm ở đây cho tới khi được đẩy lên ổ từ xa.
  Chỉ đổi ổ cache khi không còn tệp nào chờ đẩy (bảng `remote_syncs` trống).
- Ổ từ xa `sftp` được đọc và ghi qua ổ cache trên; ghi chờ được đẩy lên máy chủ SFTP bởi
  `RemoteSyncJob` mỗi phút. Khai báo `host`, `port` (mặc định 22), `root` (bỏ trống = thư mục của tài
  khoản), `username` và đúng một trong `password` (mã hóa bằng `APP_KEY`) hoặc `key_path`. Khóa riêng là
  đường dẫn tệp trên máy chủ chạy LaraNAS, không lưu trong DB, và không được có passphrase.
  `known_hosts` là cách kiểm tra khóa máy chủ: `add` (mặc định, ghi khóa ở lần kết nối đầu vào
  `~/.ssh/known_hosts` của user chạy LaraNAS rồi từ chối nếu khóa đổi), `strict` (chỉ nhận máy chủ đã có
  trong tệp đó) hoặc `accept` (không kiểm tra, chỉ để thử).
- Ổ `webdav` (Nextcloud, Synology, QNAP, Apache…) dùng cùng cơ chế cache và `RemoteSyncJob`. Khai báo
  `endpoint` (`http(s)://máy-chủ[:cổng]`), `root` (đường dẫn, ví dụ `/remote.php/dav/files/tên`),
  `username` và `password` (bỏ cả hai = ẩn danh), `timeout_secs` (1 đến 600, mặc định 30). Tùy chọn:
  `tls_version` (`1.2` hoặc `1.3`; bỏ trống = tự động, không hỗ trợ TLS 1.1 trở xuống) và `proxy` (proxy
  HTTP dạng `http://máy-chủ:cổng`, không kèm tài khoản). Mật khẩu được mã hóa bằng `APP_KEY`. Chứng chỉ HTTPS phải hợp lệ với hệ điều
  hành và khớp địa chỉ. Với NAS dùng chứng chỉ tự ký, khai báo `cert_sha256`: LaraNAS chỉ tin đúng chứng
  chỉ có vân tay SHA-256 đó (không xét tên máy và ngày hết hạn). Khi thêm ổ thất bại vì chứng chỉ, thông
  báo lỗi có vân tay máy chủ đang dùng; hãy so với chứng chỉ trên NAS trước khi điền.
  `trust_first_certificate: true` tự lấy vân tay đó lúc tạo ổ nếu chứng chỉ chưa được tin cậy, rồi từ chối
  khi nó đổi; máy giả mạo ở đúng lần kết nối đầu sẽ không bị phát hiện, nên chỉ dùng trên mạng tin cậy.
- Ổ `ftp` cũng dùng cùng cơ chế cache và `RemoteSyncJob`. Khai báo `host`, `port` (mặc định 21), `root`
  (bỏ trống = thư mục gốc của máy chủ FTP, không phải thư mục của tài khoản), `username` và `password`
  (bỏ cả hai = ẩn danh), `timeout_secs` (1 đến 600, mặc định 30). Mật khẩu được mã hóa bằng `APP_KEY`.
  `tls` mặc định là `true`: FTPS kiểu explicit (`AUTH TLS`), không tự chuyển về FTP thường khi máy chủ
  không hỗ trợ; chứng chỉ phải hợp lệ với hệ điều hành như WebDAV. `tls: false` gửi mật khẩu và dữ liệu
  không mã hóa, chỉ dùng trong mạng nội bộ tin cậy. Chưa hỗ trợ FTPS implicit (cổng 990) và chế độ
  active: máy chủ phải mở dải cổng passive. Tên tệp tiếng Việt cần máy chủ dùng UTF-8.
- `DISKS_MAX_LOCAL_MOUNT_ROOT` (tùy chọn): giới hạn `mount_path` của ổ local phải nằm trong thư mục
  này.

**Index dữ liệu có sẵn.** Thêm ổ không tự đưa tệp đã có trên ổ vào LaraNAS. Nút **Index dữ liệu** của
từng ổ (local, S3, SFTP, WebDAV, FTP) làm việc đó: duyệt tới thư mục cần lấy, chọn người dùng và vai
trò, rồi bắt đầu. Việc index chạy nền trong queue worker, có tiến độ và nút hủy.

- Tệp giữ nguyên chỗ trên ổ, không sao chép; thư mục đã chọn thành một thư mục dưới Home, thư mục con
  được dựng lại theo cây trên ổ. Tệp tính vào quota của người nhận, kể cả khi vượt quota.
- Index lại cùng thư mục chỉ thêm tệp mới. Tệp đã index trước đó chỉ đổi chủ khi chọn **Chuyển cả tệp đã
  index trước đó**; vai trò của người cũ vẫn còn, gỡ ở nút **Thư mục**. Tệp bị xóa hay đổi nội dung thẳng
  trên ổ không được cập nhật.
- Không index: tệp của chính LaraNAS (chunk, phiên bản, cache, thumbnail), tên bắt đầu bằng dấu chấm,
  `@eaDir`, `#recycle`, `#snapshot`, `$RECYCLE.BIN`, `System Volume Information`, `lost+found`,
  `Thumbs.db`, `desktop.ini`, thư mục rỗng. Đường dẫn dài quá 255 ký tự được tính là lỗi.
- **Xóa vĩnh viễn (cả khi thùng rác tự dọn) hoặc ghi đè trong LaraNAS tác động lên tệp gốc trên ổ.** Đặt
  ổ thành **chỉ đọc** để giữ nguyên bản gốc: khi đó LaraNAS không ghi đè, và xóa vĩnh viễn chỉ bỏ tệp
  khỏi LaraNAS.

Thumbnail nằm trên `FILESYSTEM_DISK`, trừ khi đặt `MEDIA_DISK`:

- `MEDIA_DISK=disk_<id>` (id của ổ ở `/admin/disks`, ví dụ `disk_3`) lưu thumbnail mới lên ổ đó. Chỉ
  dùng được ổ local hoặc S3 đang bật và ghi được; ổ không dùng được thì thumbnail mới về
  `FILESYSTEM_DISK` kèm một cảnh báo trong log.
- Thumbnail cũ vẫn đọc ở ổ cũ. Chuyển hết sang ổ mới bằng
  `cargo run -- laranas:thumbnails:regenerate` sau khi khởi động lại ứng dụng.
- Ổ còn thumbnail thì không xóa hay tắt được. Bỏ ổ đó khỏi `MEDIA_DISK`, khởi động lại, rồi chạy di
  chuyển dữ liệu: thumbnail đi cùng sang ổ đích (đích là ổ SFTP thì về `FILESYSTEM_DISK`).
- Dung lượng thumbnail không tính vào quota của ổ.

### Chỉ mục nội dung tệp

`SEARCH_CONTENT_INDEX=true` (mặc định tắt) bật chỉ mục nội dung txt, pdf và docx: văn bản được trích
ra sau khi upload và lưu đã bỏ dấu, để tìm kiếm tìm được theo nội dung tệp.

### Redis

Để trống `REDIS_URL` là tắt Redis: session, cache và queue dùng database. Khi có Redis, đặt
`REDIS_URL=redis://127.0.0.1:6379` rồi chọn từng thành phần muốn chuyển: `CACHE_STORE=redis`,
`QUEUE_CONNECTION=redis`, `SESSION_DRIVER=redis`.

## Chạy bằng Docker

Hai service trong `compose.yaml`: `app` (server, publish cổng `8000`) và `worker` (`queue:work`).
Image `laranas:local` build từ `Dockerfile`: stage build `rust:1.100-slim-bookworm` (mặc định profile
`debug`), runtime `debian:bookworm-slim` có `optipng` và `pngquant`, chạy dưới user `laranas`.
`Dockerfile` đã đặt `SERVER_HOST=0.0.0.0` nên container nhận kết nối từ ngoài.

Điều kiện trước:

- `.env` đã có đủ các biến bắt buộc như [bước 3](#3-tạo-env), gồm `APP_KEY`. Container nhận các biến
  này qua `env_file` của `compose.yaml` (biến được đưa vào môi trường container; file `.env` không
  được chép vào image). Vì vậy tạo khóa trên máy chủ (`cargo run -- key:generate`, hoặc
  `openssl rand -base64 32` với tiền tố `base64:`): `key:generate` chạy trong container không sửa
  được `.env` của máy chủ.
- `.env` cần thêm tay `DB_PASSWORD` (mật khẩu của role `laranas`; không có trong `.env.example`):
  `compose.yaml` dùng biến này để dựng `DATABASE_URL` trỏ về `host.docker.internal`.
- Không đặt `SERVER_HOST` khác `0.0.0.0` trong `.env`: biến từ `.env` (nạp qua `env_file`) ghi đè
  `SERVER_HOST=0.0.0.0` của `Dockerfile`, và container sẽ không nhận kết nối từ ngoài.
- `host.docker.internal` là tên mà Docker cho phép container dùng để trỏ về máy chủ. PostgreSQL phải
  lắng nghe trên máy chủ ở cổng `5432`; S3 ở cổng `9000` chỉ cần khi `FILESYSTEM_DISK=s3`.
  `compose.yaml` ghi đè `DATABASE_URL`, `AWS_ENDPOINT` về `host.docker.internal` và để trống
  `DASHBOARD_DISK_PATH`. Khác vậy thì sửa phần `environment` trong `compose.yaml`.
- Trên Linux, `host.docker.internal` không có sẵn: thêm
  `extra_hosts: ["host.docker.internal:host-gateway"]` vào từng service.

```bash
bun run build
docker compose build                        # bản release: docker compose build --build-arg PROFILE=release
docker compose run --rm app migrate
docker compose run --rm app laranas:db-seed --demo   # cần SEED_DEMO_PASSWORD trong .env
docker compose up -d                        # http://127.0.0.1:8000
```

Lưu ý:

- Chưa có service scheduler. Chạy thủ công `docker compose run --rm app schedule:work`, hoặc thêm
  service `command: ['laranas', 'schedule:work']`.
- `compose.yaml` không mount volume nào: với `FILESYSTEM_DISK=local`, tệp upload mất khi container
  được tạo lại. Mount volume cho `/app/storage` hoặc dùng disk S3.
- `docker compose exec app queue:failed`, `docker compose logs -f worker` để xem hàng đợi.

## Đưa lên server

1. Build: `cargo build --release` và `bun run build` (dùng SSR thì `bun run build:ssr` và đặt
   `INERTIA_SSR=true`).
2. Đưa lên server: binary `target/release/laranas`, `public/`, `resources/views/`, `storage/` (và
   `bootstrap/ssr/` nếu dùng SSR). Chạy binary từ thư mục chứa ba thư mục đó.
3. `.env` production: `APP_ENV=production`, `APP_DEBUG=false`, `APP_URL=https://nas.example.com`,
   `APP_KEY`/`JWT_SECRET`/`URL_SIGNER_KEY` khác bộ của máy dev, `HEALTH_SECRET_TOKEN`, `MAIL_*`.
   Tải lên nằm ở `storage/` chỉ bền khi server giữ thư mục đó; nên dùng disk S3.
4. Migrate trước khi phiên bản mới nhận request: `./laranas migrate --force` (`--force` vì ở
   production lệnh này hỏi xác nhận). Nếu có nhiều server, chỉ chạy migrate trên một server.
5. Chạy server và worker dưới process manager, scheduler bằng cron. Cả ba chạy dưới cùng một user
   (user đó phải đọc được `.env` và ghi được `storage/`); cron của user đó (`crontab -e`). Ví dụ dưới
   đây chạy dưới user hệ thống `laranas`:

```ini
# /etc/systemd/system/laranas.service
[Unit]
Description=LaraNAS server
After=network.target

[Service]
User=laranas
WorkingDirectory=/srv/laranas
ExecStart=/srv/laranas/laranas
Restart=always

[Install]
WantedBy=multi-user.target
```

```ini
# /etc/systemd/system/laranas-worker.service
[Unit]
Description=LaraNAS queue worker
After=network.target

[Service]
User=laranas
WorkingDirectory=/srv/laranas
ExecStart=/srv/laranas/laranas queue:work --concurrency=4
Restart=always
KillSignal=SIGTERM
TimeoutStopSec=150

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload && sudo systemctl enable --now laranas laranas-worker
```

```cron
* * * * * cd /srv/laranas && ./laranas schedule:run >> /dev/null 2>&1
```

Mỗi lần deploy:

- `./laranas migrate --force`, rồi mới khởi động phiên bản mới (xem bước 4).
- Restart server **và** worker: worker chạy binary cũ cho tới khi được khởi động lại
  (`./laranas queue:restart` báo các worker tự thoát để process manager kéo lại; cần cache store dùng
  chung như `database` hoặc `redis`).
- `./laranas responsecache:clear` khi đổi giao diện trang `/login` hoặc asset frontend (HTML
  `/login` được cache tối đa `RESPONSE_CACHE_LIFETIME_SECONDS`).

Reverse proxy và cache:

- Trỏ health check về `/up`.
- `SERVER_IDLE_TIMEOUT` (mặc định 75 giây) phải lớn hơn idle timeout của proxy phía trước.
- App chưa khai báo `trust_proxies`: đứng sau reverse proxy, `request.ip()` là IP của proxy, nên giới
  hạn đăng nhập sai (`LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE`, tính theo cặp username|IP) và geoIP của
  suspicious-login (khi bật) đều thấy IP proxy. Cần IP thật của client thì thêm
  `middleware.trust_proxies(["10.0.0.0/8"])` trong `src/app.rs`, với dải IP của proxy (sửa code,
  build lại).
- Không đặt cache HTML ở reverse proxy cho trang có nonce CSP: nonce nằm trong HTML và header, bản
  cache sẽ phát lại nonce cũ. (`response_cache` của app đã tự bỏ qua các trang này.)
- Reverse proxy nên giới hạn body của `POST /csp-report` (giới hạn mặc định của framework là 2 MB;
  handler từ chối trên 16 KiB bằng 413).
- Bật CSP lần đầu: đặt `CSP_REPORT_ONLY=true`, xem log `csp violation reported`, chỉnh chính sách rồi
  mới chuyển về `false`.

## Các lệnh hữu ích

Chạy dưới dạng `cargo run -- <lệnh>` (production: `./laranas <lệnh>`).

| Lệnh | Việc |
| --- | --- |
| `migrate` / `migrate:status` | Chạy migration còn thiếu / xem migration nào đã chạy |
| `laranas:db-seed [--demo]`, `laranas:seed-admin` | Seed |
| `laranas:thumbnails:regenerate` | Tạo lại thumbnail cho mọi ảnh còn sống (chạy trực tiếp, không qua queue) |
| `laranas:chunks:gc` / `:reconcile` / `:tier` / `:backfill` | Bảo trì chunk store: dọn chunk mồ côi, đối chiếu `ref_count`, chuyển chunk cũ sang ổ `cold`, chuyển phiên bản kiểu cũ sang chunk store |
| `queue:work` | Chạy worker (`--queue=`, `--concurrency=`, `--sleep=`, `--max-jobs=`, `--stop-when-empty`) |
| `queue:failed` / `queue:retry` / `queue:restart` | Xem, chạy lại job lỗi; báo worker khởi động lại |
| `schedule:list [-v]` / `schedule:work` / `schedule:run` | Xem và chạy scheduler |
| `health:check` / `health:list` | Chạy và xem kết quả health check |
| `responsecache:clear` | Xóa cache phản hồi (trang `/login`) |
| `activitylog:clean` | Xóa nhật ký hoạt động cũ hơn `ACTIVITYLOG_CLEAN_AFTER_DAYS` |
| `route:list`, `list`, `help <lệnh>` | Liệt kê route, lệnh; trợ giúp |

`laranas:chunks:gc`, `:tier`, `:reconcile` chạy tay chính là ba job định kỳ ở đầu tài liệu
(`ChunkGcJob`, `ChunkTierJob`, `ChunkReconcileJob`). `laranas:thumbnails:regenerate` và
`laranas:chunks:backfill` không có lịch, chạy tay khi cần.

## Xử lý sự cố

**App không khởi động, báo `the environment is invalid` kèm `JWT_SECRET`, `URL_SIGNER_KEY` hoặc
`APP_URL` là required.** Ba biến này bắt buộc với mọi lệnh, kể cả lệnh console. Đã điền trong `.env`
mà vẫn báo thiếu: một dòng sai cú pháp trong `.env` làm cả file không nạp được, và thông báo
``line N (`TEN_BIEN`) is invalid`` in ra trước đó. Thường gặp: giá trị có `$` hoặc khoảng trắng mà
không bọc nháy, đường dẫn Windows chứa `\`. `JWT_SECRET` và `URL_SIGNER_KEY` cần ≥ 32 ký tự.

**Log khi khởi động có dòng `storage disks not loaded at boot`.** Database chưa migrate, hoặc lỗi
khi nạp ổ đĩa. Chạy `cargo run -- migrate`, rồi `cargo run -- migrate:status` để kiểm tra.

**Đăng nhập được nhưng trang trắng hoặc thiếu CSS; test CSP fail.** Chưa build frontend: chạy
`bun run build`, hoặc dùng `bun run dev` để có Vite dev server.

**Ảnh upload xong không có thumbnail; tệp văn bản không tìm thấy theo nội dung.** Worker chưa chạy:
`cargo run -- queue:work`. Job đã nằm trong hàng đợi nên khởi động worker xong sẽ được xử lý. Worker
đang chạy mà vẫn thiếu: xem job lỗi bằng `cargo run -- queue:failed` và chạy lại bằng `queue:retry`.
Ảnh cũ tạo lại bằng `cargo run -- laranas:thumbnails:regenerate`. Tìm theo nội dung cần
`SEARCH_CONTENT_INDEX=true` và chỉ được lập sau khi upload.

**`/admin/health` báo `queue` hoặc `scheduler` lỗi.** Thiếu worker hoặc scheduler (xem đầu tài liệu).

**Mọi request API trả `419`** (chỉ gặp khi gọi API bằng script hoặc `curl`; trình duyệt tự làm đúng
trình tự). Trình tự CSRF: GET một trang → POST `/api/v1/auth/login` → GET lại trang (cookie
`XSRF-TOKEN` đổi sau đăng nhập) → mới gửi cookie đó, URL-decode, ở header `X-XSRF-TOKEN`. Gửi
`Sec-Fetch-Site: same-origin` cũng qua được CSRF. Với `curl` trong Git Bash, cookie jar phải là
đường dẫn Windows (`C:/.../cookies.txt`), không phải `/tmp/...`, nếu không curl không gửi cookie.

**User có vai trò trong DB nhưng vẫn `403` khi upload.** Vai trò được gán bằng SQL tay dễ lệch
`guard_name` hoặc `model_type`. Tạo user và gán vai trò qua app (seed `--demo`, trang `/admin/users`
hoặc `/api/v1/admin/users/set-role`). Kiểm tra:

```sql
SELECT r.name, r.guard_name, m.model_type
FROM model_has_roles m JOIN roles r ON r.id = m.role_id
WHERE m.model_id = <id>;
```

Kết quả phải có `guard_name='api'` và `model_type='App\Models\User'`.

**Tải lên trả `413`.** Đường multipart (`POST /api/v1/file/upload`: form tải lên cũ mở qua
`?new=upload`, tạo mục link, và các client API) giới hạn bởi `UPLOAD_MAX_SIZE_MB` (mặc định 100 MiB,
tính trên cả body). Đường delta sync (nút Mới, kéo-thả): ghi đè tệp đã có tối đa 64 MiB; tệp mới
không giới hạn ngoài quota.

**Postgres báo lỗi encoding khi lưu tên tiếng Việt** (`character with byte sequence 0x… in encoding
"UTF8" has no equivalent in encoding "WIN1252"`). Database không tạo bằng `UTF8`; tạo lại với
`ENCODING 'UTF8' TEMPLATE template0` (thêm `LC_COLLATE 'C' LC_CTYPE 'C'` trên cluster không phải
UTF8). Riêng các bản sao database của test không tạo tay được — xem
[Môi trường test](#môi-trường-test). Trong test, lỗi này còn gặp ở `to_char()`: trên cluster có
locale tiếng Việt (`Vietnamese_Vietnam.1252`, như cluster FlyEnv trên Windows), `to_char()` báo lỗi
này trong mọi database `WIN1252` dù chạy được ở database `laranas` (đã tạo `UTF8`), nên dễ tưởng là
lỗi của test. Không dùng `to_char` trong SQL của app; cast bằng `::date::text`.

**Thư mục lạ trong `storage/app/tmp`.** Tiến trình bị chết giữa chừng để lại thư mục tạm (đã
gitignore); xóa tay được khi không có request đang chạy.

**`disk_p16_hash_verify_prop` báo `a different object already exists at versions/N/N on the target
disk`, chỉ ở máy dev.** Test chuyển file vào disk mặc định, tức thư mục thật `storage/app/private`
của dự án; object còn sót từ những lần chạy trước nằm sẵn ở đường dẫn `versions/<id>/<n>`. CI luôn
bắt đầu từ thư mục trống nên không gặp. Xóa các object đó sau khi chắc DB dev không còn tham chiếu
(bảng `file_versions`).

## Kết nối app Nextcloud (WebDAV)

Lớp tương thích Nextcloud bật sẵn (`NEXTCLOUD_COMPAT=true`): app Nextcloud Android/desktop đăng
nhập bằng Login Flow v2 hoặc app password, rồi làm việc qua `/remote.php/dav`, `/status.php`,
`/ocs/v2.php/cloud/*`. Không cần cấu hình thêm ngoài HTTPS ở triển khai thật (app password đi
trong header Basic). Hợp đồng từng endpoint: `docs/spec-nextcloud-compat.md`; điểm lệch có chủ ý:
`docs/spec-nextcloud-compat.md` §7.1. Tắt bằng `NEXTCLOUD_COMPAT=false` (không route nào được đăng
ký, app password đã cấp cũng hết hiệu lực).

**Proxy ngược phải chuyển tiếp nguyên vẹn** các tiền tố `/status.php`, `/remote.php/`, `/ocs/`,
`/index.php/` (kể cả method WebDAV `PROPFIND`/`MKCOL`/…, header `Authorization`, `Destination`,
`Depth`, `X-OC-Mtime`, `Overwrite`) — không Rewrite/sanitize gì trên các tiền tố đó.
