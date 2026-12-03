# ⚙️ AgriTech API — High-Performance Rust REST Backend

> **Enterprise-Grade RESTful API untuk AgriTech Smart Farming Ecosystem**  
> Dibangun dengan **Rust (Axum + SQLx)**, **PostgreSQL**, presisi mutlak **`rust_decimal`**, PostgreSQL JSONB Audit Triggers, dan dokumentasi interaktif **OpenAPI / Swagger UI**.

Untuk dokumentasi lengkap sistem dan arsitektur monorepo, silakan lihat [README.md Utama di Root Proyek](../README.md).

---

## 📑 Daftar Isi

- [Arsitektur & Struktur Direktori Backend](#-arsitektur--struktur-direktori-backend)
- [Pilar Domain API](#-pilar-domain-api)
- [Prinsip Desain, Keamanan & Integritas Data](#-prinsip-desain-keamanan--integritas-data)
- [Panduan Menjalankan API (Local)](#-panduan-menjalankan-api-local)
- [Deployment Produksi (Railway)](#-deployment-produksi-railway)
- [Dokumentasi Swagger UI](#-dokumentasi-swagger-ui)
- [Pengujian & Verifikasi Mutu](#-pengujian--verifikasi-mutu)

---

## 📂 Arsitektur & Struktur Direktori Backend

Kode backend menerapkan arsitektur modular berlapis (*Layered Domain-Driven Design*):

```text
agritech-api/
├── migrations/                 # Skrip migrasi DDL SQLx PostgreSQL (000001 s/d 000014)
│   ├── 20261122000001_init_schema.sql
│   ├── 20261122000002_master_farm_infra.sql
│   ├── 20261122000003_master_supply_chain.sql
│   ├── 20261122000004_inventory_warehouse_ledger.sql
│   ├── 20261122000005_planting_sessions_and_daily_readings.sql
│   ├── 20261123000006_cleanup_qa_test_artifacts.sql
│   ├── 20261124000007_restructure_5_pillar_hierarchy.sql
│   ├── 20261124000008_plan_sop_and_tasks.sql
│   ├── 20261125000009_finance_purchases_and_sales.sql
│   ├── 20261126000010_adjust_sales_quantity_check_constraint.sql
│   ├── 20261126000011_finance_hpp_and_tax.sql
│   ├── 20261127000012_reports_audit_and_modules.sql
│   ├── 20261128000013_cleanup_module_groups_and_taxonomy.sql
│   └── 20261203000014_tax_taxpayer_type_and_threshold.sql
│
├── src/
│   ├── common/                 # Modul utilitas bersama
│   │   ├── extractor.rs        # AppJson wrapper untuk parsing request body
│   │   ├── error.rs            # AppError, JSON error envelope, & SQLSTATE Error Humanizer
│   │   ├── precision.rs        # Helper pembulatan desimal moneter (rust_decimal)
│   │   ├── time.rs             # Helper waktu WIB (UTC+7)
│   │   └── validation.rs       # Validator username, telepon, dan string non-empty
│   ├── docs/                   # Definisi Utoipa OpenAPI 3.0 & tema Swagger UI
│   ├── infra/                  # Database pool, auto-migrator, dan idempotent seeder
│   ├── middleware/             # Verifikasi token JWT, dynamic RBAC guard, & Anti-IDOR exempt rules
│   ├── modules/                # 5 Pilar Domain Modules
│   │   ├── auth/               # Autentikasi JWT (Bearer & Cookie), register, login
│   │   ├── masters/            # Tanaman, lokasi, instalasi, barang, supplier, customer, user, role, module
│   │   ├── plan/               # SOP agronomi berversi & manajemen task Kanban
│   │   ├── production/         # Sesi tanam, telemetri daily readings, stok gudang & opname
│   │   ├── finance/            # Pembelian, penjualan panen, engine HPP, pajak UMKM (UU HPP)
│   │   └── reports/            # Buku besar arus kas (summary), audit trail (audit), AI audit (ai_audit)
│   ├── config.rs               # Konfigurasi aplikasi dari environment variable
│   ├── lib.rs                  # Registrasi router & application state builder
│   └── main.rs                 # Binary entrypoint & listener server Axum
│
├── tests/                      # Suite pengujian integrasi (Black-box HTTP testing)
├── Cargo.toml                  # Dependensi crate & metadata proyek
└── .env.example                # Template variabel lingkungan
```

Setiap modul di bawah `src/modules/<nama_modul>/` memiliki pemisahan tanggung jawab yang konsisten:
- `dto.rs`: Struktur data request dan response JSON beserta skema OpenAPI (`ToSchema`).
- `repository.rs`: Interaksi query SQL murni dengan PostgreSQL via SQLx.
- `service.rs`: Logika bisnis, validasi, dan komputasi deterministik (`rust_decimal`).
- `handler.rs`: HTTP handlers pemroses request, ekstraktor `AuthUser`/`AppJson`, dan perakit HTTP status.
- `mod.rs`: Pendaftaran sub-router Axum dan ekspor sub-modul.

---

## 🏛️ Pilar Domain API

1. **Auth & Self-Service Profile (`/api/v1/auth`, `/api/v1/masters/users/profile*`):**
   - `POST /api/v1/auth/login` & `/register`: Login JWT stateless (`Bearer` / Cookie `token`) dengan hashing `bcrypt` (cost `12`).
   - **Self-Service Profile (Exempt RBAC — semua user aktif):**
     - `GET /api/v1/masters/users/profile` *(alias: `/api/v1/users/profile`)*: Profil lengkap akun yang sedang login (`auth_user.user_id`).
     - `PUT /api/v1/masters/users/profile` *(alias: `/api/v1/users/profile`)*: Pembaruan mandiri `name` & `email` (cek konflik email *case-insensitive* `409 Conflict`).
     - `PUT /api/v1/masters/users/profile/password` *(alias: `/api/v1/users/profile/password`)*: Ganti password mandiri dengan verifikasi `bcrypt::verify` atas `current_password`, proteksi anti-reuse, dan hashing ulang cost `12`.
2. **Pilar 1 — Masters (`/api/v1/masters/*`):** Katalog tanaman, lokasi kebun, unit meja tanam, kategori & katalog barang, vendor, pelanggan, pengguna, hak akses role (RBAC), dan modul navigasi sistem.
3. **Pilar 2 — Plan (`/api/v1/plan/*`):** Repositori SOP budidaya berversi (`/sop`) dan papan tugas Kanban (`/tasks`).
4. **Pilar 3 — Production (`/api/v1/production/*`):** Pelacakan sesi tanam (`/sessions`) beserta `active_targets` dinamis, pencatatan telemetri harian (`/daily-readings`), dan kartu stok gudang + opname (`/inventory`).
5. **Pilar 4 — Finance (`/api/v1/finance/*`):**
   - `/purchases`: Faktur pembelian multi-item dengan auto-sync stok & *moving average cost*.
   - `/sales`: Pencatatan penjualan panen, tracking piutang, dan subsidi ongkir.
   - `/hpp`: Mesin alokasi biaya HPP prorata lubang tanam harian & penguncian snapshot imutabel.
   - `/tax`: Otomasi PPh Final UMKM (**UU HPP & PP 55/2022**) mendukung **WP Orang Pribadi (`Individual` — bebas pajak s/d omzet kumulatif YTD Rp 500 Juta dengan algoritma *crossover* & status `EXEMPT`)** vs **WP Badan Usaha (`Corporate`)**, plus pencatatan NTPN & jatuh tempo tanggal 15.
6. **Pilar 5 — Reports (`/api/v1/reports/*`):**
   - `GET /api/v1/reports/summary`: Buku besar arus kas gabungan (*Cashflow Ledger*) & KPI profitabilitas periode.
   - `GET /api/v1/reports/audit` & `GET /api/v1/reports/audit/modules`: Jejak audit imutabel otomatis dari trigger PostgreSQL JSONB (`old_data` / `new_data`).
   - `GET /api/v1/reports/ai-audit/scan`: Mesin deteksi anomali deterministik 4-aturan (Purchase Price Spike, HPP Spike, Sales Margin/Piutang, Inventory Stockout/Low Stock) & skor kesehatan bisnis.

---

## 🛡️ Prinsip Desain, Keamanan & Integritas Data

- **Anti-Floating Point Drift:** Seluruh operasi moneter, yield panen, HPP, dan pajak wajib menggunakan `rust_decimal::Decimal` (kolom PostgreSQL `NUMERIC(14, 2)`, `NUMERIC(16, 2)`, & `NUMERIC(6, 4)`).
- **Fail-Closed RBAC & Anti-IDOR Exact-Match Exempt Rules (`src/middleware/auth.rs`):**
  - Endpoint di luar whitelist publik wajib melewati autentikasi JWT dan pengecekan `u.is_active && r.is_active` di database.
  - Pengecualian RBAC (`is_path_exempt`) menggunakan *exact-match* ketat dan *method-strict* (`PUT` hanya diizinkan pada `/profile` dan `/profile/password`; `PUT /roles/{own_role_id}`, `DELETE /profile`, dan `PUT /users/:id` tetap ditolak `403 Forbidden`).
  - Mutasi profil menggunakan `auth_user.user_id` dari JWT dan query SQL *least-privilege* terpisah (`update_own_profile` & `update_own_password`).
- **SQLSTATE-to-Business Error Humanizer (`src/common/error.rs`):** Seluruh pelanggaran constraint PostgreSQL (`23503` Foreign Key, `23505` Unique, `23514` Check termasuk `chk_tax_settings_*`, `23502` Not-Null, `22003` Overflow, `22001` Truncation, `22P02` Format) diterjemahkan otomatis menjadi pesan Bahasa Indonesia yang ramah pengguna tanpa membocorkan detail teknis SQL.
- **JSONB-Safe PostgreSQL Audit Triggers (`fn_record_audit_log`):** Seluruh mutasi tabel inti tercatat otomatis pada `audit_logs` secara *append-only* dengan semantik aksi `CREATE`, `UPDATE`, `DELETE`, `LOGIN`, `LOCK`, dan `ADJUST`.
- **Standard JSON Envelope:** Seluruh response menggunakan format seragam:
  ```json
  {
    "status": 200,
    "message": "Deskripsi hasil operasi",
    "data": {},
    "error": null
  }
  ```

---

## 🚀 Panduan Menjalankan API (Local)

1. **Masuk ke folder `agritech-api`:**
   ```bash
   cd agritech-api
   ```

2. **Buat file `.env`:**
   ```bash
   cp .env.example .env
   ```
   *Sesuaikan parameter koneksi database:*
   ```env
   PORT=8080
   ENV=development
   DB_HOST=localhost
   DB_PORT=5432
   DB_USER=postgres
   DB_PASSWORD=your_password
   DB_NAME=agritech_db
   JWT_SECRET=super_secret_jwt_key_at_least_32_characters_long
   JWT_EXPIRATION_HOURS=24
   CORS_ORIGIN=http://localhost:3000
   ENABLE_SWAGGER=true
   ```

3. **Jalankan Server:**
   ```bash
   cargo run
   ```
   *Server akan otomatis menjalankan seluruh migrasi SQLx (`000001..000014`) dan database seeder idempoten.*

---

## ☁️ Deployment Produksi (Railway)

Service backend Rust dirancang *cloud-native* untuk deployment di **Railway** bersama **Managed PostgreSQL**:
1. Hubungkan repositori dengan Root Directory `agritech-api` (atau Dockerfile Rust multi-stage).
2. Atur variabel lingkungan produksi di Railway:
   - `PORT` *(diisi otomatis oleh Railway)*
   - `ENV=production`
   - `DATABASE_URL` *(atau `DB_HOST`, `DB_PORT`, `DB_USER`, `DB_PASSWORD`, `DB_NAME` dari plugin PostgreSQL Railway)*
   - `JWT_SECRET` *(minimal 32 karakter acak kuat)*
   - `JWT_EXPIRATION_HOURS=24`
   - `CORS_ORIGIN=https://<domain-frontend-vercel>.vercel.app`
   - `ENABLE_SWAGGER=false` *(atau `true` untuk lingkungan staging/portofolio)*
3. Saat container aktif, `agritech-api` otomatis mengeksekusi migrasi SQLx (`000001..000014`) dan seeding awal secara aman & idempoten.

---

## 📖 Dokumentasi Swagger UI

Dokumentasi interaktif OpenAPI 3.0 dapat diakses langsung pada peramban saat `ENABLE_SWAGGER=true`:

- **Swagger UI:** `http://localhost:8080/swagger-ui`
- **OpenAPI JSON Spec:** `http://localhost:8080/api-docs/openapi.json`

---

## 🧪 Pengujian & Verifikasi Mutu

```bash
# 1. Pengecekan formatting kode
cargo fmt --check

# 2. Linter ketat tanpa toleransi warning
cargo clippy --all-targets -- -D warnings

# 3. Menjalankan seluruh test suite (Unit & Integration Tests)
cargo test
```
