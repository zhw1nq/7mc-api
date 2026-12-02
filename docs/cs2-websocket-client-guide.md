# CS2 WebSocket Telemetry Client Guide (Rust `7mc-api`)

> Tài liệu hướng dẫn cập nhật CS2 WebSocket client/plugin từ bản NestJS cũ sang Rust `7mc-api` (`/ws/cs2`).

---

## 1. Kết nối & Protocol

- **URL / Path**: `wss://<DOMAIN_WS>/ws/cs2` (mặc định prod: `https://ws.vhming.com`, dev: `http://localhost:41828`)
- **Mode & Domain Guard**: Bắt buộc `APP_MODES` bật `websocket` và request gửi đúng domain cấu hình trong `DOMAIN_WS` (sai domain / gọi qua IP trực tiếp trả `403 Forbidden`).
- **Protocol**: Socket.IO v4 (Engine.IO HTTP polling + WebSocket upgrade) at `/ws/cs2`
- **Namespace**: `/` (mặc định)

> **Lưu ý quan trọng**: Hỗ trợ `?token=` trên URL query **đã bị loại bỏ hoàn toàn**.

---

## 2. Xác thực 3 lớp (AND-Gate bắt buộc)

Cả **3 lớp** dưới đây đều phải hợp lệ đồng thời (trừ khi chạy local dev với `APP_ENV=development` và `AUTH_DEV_SKIP=true`):

| Lớp | Biến môi trường trên Rust API | Vị trí gửi từ CS2 Client |
| --- | --- | --- |
| **Lớp 1** | `CS2_TELEMETRY_KEY` | HTTP Header: `X-Telemetry-Key` (kiểm tra ngay ở HTTP Guard trước khi Engine.IO tạo session) |
| **Lớp 2** | `CS2_TELEMETRY_SECONDARY_KEY` | Socket.IO `CONNECT` `auth.secondaryKey` **hoặc** HTTP Header `X-Telemetry-Secondary-Key` |
| **Lớp 3** | `CS2_TELEMETRY_ACCEPT_TOKEN` | Trường `acceptToken` trong payload của event `server:identify` |

---

## 3. Luồng Events

### 3.1. `server:identify` (Bắt buộc trước khi gửi telemetry)

Gửi ngay sau khi `connect` thành công để bind socket với `server.id` trong database:

```json
{
  "hostname": "7-Mau Retake #1",
  "address": "103.x.x.x",
  "port": 27015,
  "acceptToken": "<CS2_TELEMETRY_ACCEPT_TOKEN>"
}
```

- **Thành công**: Server trả event `identified`:
  ```json
  {
    "event": "identified",
    "sId": 1,
    "status": "starting"
  }
  ```
- **Thất bại**: Server trả event `error` (`{ "message": "Handshake rejected" }`) và **ngắt kết nối ngay lập tức (1-shot disconnect)**.

### 3.2. `server:catalog` (Tùy chọn)

Lấy danh sách server đã đăng ký trong database.

- **Out**: `server:catalog` -> `{ "event": "server:catalog", "servers": [...] }`

### 3.3. `server:info` & `server:score` (Telemetry liên tục)

Chỉ gửi sau khi đã nhận `identified`. **Không bị rate limit** đối với telemetry hợp lệ.

- `server:info`: cập nhật thông tin map, số người chơi, trạng thái online (`TTL 20s` trong Redis).
- `server:score`: cập nhật tỉ số live của trận đấu (`TTL 20s` trong Redis).

> **Heartbeat**: Nếu server im lặng quá `20s` không gửi `server:info` hoặc `server:score`, reaper loop (chạy mỗi `5s`) sẽ đánh dấu server `server:offline`.

---

## 4. Code mẫu (`socket.io-client` v4)

```ts
import { io } from 'socket.io-client';

const socket = io('https://ws.vhming.com', {
  path: '/ws/cs2',
  transports: ['websocket', 'polling'],
  extraHeaders: {
    'X-Telemetry-Key': process.env.CS2_TELEMETRY_KEY!,
    'X-Telemetry-Secondary-Key': process.env.CS2_TELEMETRY_SECONDARY_KEY!,
  },
  auth: {
    secondaryKey: process.env.CS2_TELEMETRY_SECONDARY_KEY!,
  },
});

socket.on('connect', () => {
  socket.emit('server:identify', {
    hostname: '7-Mau Server #1',
    address: '103.x.x.x',
    port: 27015,
    acceptToken: process.env.CS2_TELEMETRY_ACCEPT_TOKEN!,
  });
});

socket.on('identified', (data) => {
  console.log('Identified server:', data);
});

socket.on('error', (err) => {
  console.error('Bridge error:', err);
});
```

---

## 5. Quy tắc chống Brute-Force & Bảo vệ

- **Telemetry hợp lệ**: Không giới hạn tốc độ (`0` rate limit).
- **Sai key / sai token / spam gói lỗi**:
  - Sai quá `5` lần trong `15 phút` (`3` lần nếu tái phạm) sẽ bị ban IP theo cấp độ: `5 phút -> 30 phút -> 24 giờ`.
  - Khi hệ thống phát hiện tấn công diện rộng (`>= 150` lỗi / `60s`), chế độ Strict Mode tự động giảm ngưỡng ban còn `2` lần sai.
  - Gửi `10` gói sai định dạng hoặc chưa định danh trong `60s` sẽ bị ngắt kết nối.
