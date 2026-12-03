-- Up Migration: Upgrade Modul Perpajakan UMKM — Jenis Wajib Pajak (Individual vs Corporate),
-- Batas Bebas Pajak Omzet Tahunan (UU HPP & PP 55/2022), & Indeks Agregasi YTD

-- 1. Tambahkan kolom Jenis Wajib Pajak & Batas Bebas Pajak (PTKP Omzet) pada tax_settings
ALTER TABLE tax_settings
    ADD COLUMN IF NOT EXISTS taxpayer_type VARCHAR(20) NOT NULL DEFAULT 'Individual',
    ADD COLUMN IF NOT EXISTS tax_free_threshold NUMERIC(16, 2) NOT NULL DEFAULT 500000000.00;

-- 2. Domain Invariant Constraints (Idempotent)
ALTER TABLE tax_settings
    DROP CONSTRAINT IF EXISTS chk_tax_settings_taxpayer_type;

ALTER TABLE tax_settings
    ADD CONSTRAINT chk_tax_settings_taxpayer_type CHECK (
        taxpayer_type IN ('Individual', 'Corporate')
    );

ALTER TABLE tax_settings
    DROP CONSTRAINT IF EXISTS chk_tax_settings_threshold_non_neg;

ALTER TABLE tax_settings
    ADD CONSTRAINT chk_tax_settings_threshold_non_neg CHECK (
        tax_free_threshold >= 0.00
    );

-- 3. Partial Index untuk akselerasi kueri agregasi Omzet Realized bulanan & kumulatif YTD
CREATE INDEX IF NOT EXISTS idx_sales_realized_sale_date
    ON sales (sale_date)
    WHERE status = 'Realized';
