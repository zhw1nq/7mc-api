# Hướng dẫn Deploy Production (Option 3: 2 PM2 Processes) & GitLab Self-Hosted CI/CD

## 1. Kiến trúc triển khai trên VPS (`/mnt/srv/applications-prod/7mc-api`)
Chạy chung 1 binary `7mc-api` dưới user **`zhw1nq`** thành 2 PM2 process:
- **`7mc-api-web`** (port `43382`, `.env.production.web`): phục vụ `public` (`/v2/*` qua `api.vhming.com`) + `internal` (`/internal/*` qua `internal.vhming.com`), chạy duy nhất 1 `DiscordGateway`.
- **`7mc-api-game`** (port `43384`, `.env.production.game`): phục vụ `server` (`/server/*` qua `server.vhming.com`) + `websocket` (`/ws/cs2` qua `ws.vhming.com`), tắt `DiscordGateway`.

---

## 2. Chuẩn bị lần đầu trên Server Production (dưới user `zhw1nq`)

1. Tạo thư mục deploy và phân quyền:
   ```bash
   sudo mkdir -p /mnt/srv/applications-prod/7mc-api/{config,public,storage/cs2-data,storage/logs/web,storage/logs/game}
   sudo chown -R zhw1nq:zhw1nq /mnt/srv/applications-prod/7mc-api
   ```
2. Copy 2 file env thực tế vào `/mnt/srv/applications-prod/7mc-api/` và điền đủ secret thật:
   - `.env.production.web`
   - `.env.production.game`
3. Copy 15 file ảnh fallback đã nén chuẩn (`64x64`, `8-bit RGB PNG`, `96 DPI`) vào `public/` (`1.png` .. `15.png`).
4. Cài Nginx config từ [nginx-7mc-api.conf](file:///mnt/srv/projects/zsnx-backend/RUST/project/7mc-api/docs/nginx-7mc-api.conf):
   ```bash
   sudo cp docs/nginx-7mc-api.conf /etc/nginx/sites-available/7mc-api.conf
   sudo ln -sf /etc/nginx/sites-available/7mc-api.conf /etc/nginx/sites-enabled/7mc-api.conf
   sudo nginx -t && sudo systemctl reload nginx
   ```
5. Bật PM2 tự khởi động cùng hệ điều hành dưới user `zhw1nq`:
   ```bash
   pm2 startup
   ```

---

## 3. Đăng ký GitLab Self-Hosted Runners

### Runner Verify/Build (có thể cài trên 1 hoặc nhiều máy)
Đăng ký với executor `shell` (đã cài `rustup`, `cargo`, `clippy`, `rustfmt`), tag **`rust`**.
- Tự động chạy song song `fmt-check`, `clippy-check`, `unit-tests`, `policy-guard`, `release-check` mỗi lần bạn **push lên `rust-dev`** hoặc **push Tag (`v*`)**.

### Runner Deploy Production (trên máy chạy VPS prod, dưới user `zhw1nq`)
Đăng ký `gitlab-runner` chạy service bằng `--user zhw1nq`, executor `shell`, tag **`prod-deploy`** (và có thể thêm tag `rust` nếu dùng chung).
- Khi bạn **merge hoặc push sang nhánh `production`**, pipeline tự động chạy:
  1. `verify` $\rightarrow$ `build-release` (`cargo build --release --locked`)
  2. `deploy-prod` cài binary `7mc-api` atomic (không dính lỗi `Text file busy`), đồng bộ `config/`, `public/`, `ecosystem.config.cjs`, giữ nguyên `.env.production.*` & `storage/`, reload 2 PM2 process và kiểm tra health port `43382` + `43384`.
