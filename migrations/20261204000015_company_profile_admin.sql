-- Up Migration: Paket Administrasi Usaha — Tabel Identitas & Rekening Usaha (company_profiles),
-- Trigger Audit Trail ('COMPANY'), & Registrasi Modul /masters/company (Fresh-DB Safe)

-- ============================================================================
-- 1. Tabel Identitas & Rekening Usaha (Singleton: 'company_default')
-- ============================================================================
CREATE TABLE IF NOT EXISTS company_profiles (
    id VARCHAR(50) PRIMARY KEY,
    business_name VARCHAR(150) NOT NULL DEFAULT 'AgriTech Smart Farm',
    owner_name VARCHAR(150) NOT NULL DEFAULT '',
    tagline VARCHAR(200) NOT NULL DEFAULT 'Precision Aeroponic & Hydroponic Produce',
    address TEXT NOT NULL DEFAULT '',
    phone VARCHAR(50) NOT NULL DEFAULT '',
    email VARCHAR(100) NOT NULL DEFAULT '',
    nib VARCHAR(50) NOT NULL DEFAULT '',
    npwp VARCHAR(50) NOT NULL DEFAULT '',
    bank_name VARCHAR(100) NOT NULL DEFAULT '',
    bank_account_number VARCHAR(50) NOT NULL DEFAULT '',
    bank_account_holder VARCHAR(150) NOT NULL DEFAULT '',
    invoice_footer_note TEXT NOT NULL DEFAULT 'Terima kasih atas kepercayaan Anda. Pembayaran dapat ditransfer ke rekening tertera.',
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    created_by VARCHAR(100) NOT NULL DEFAULT 'system',
    modify_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    modify_by VARCHAR(100) NOT NULL DEFAULT 'system',

    CONSTRAINT chk_company_profiles_name_nonempty CHECK (TRIM(business_name) <> '')
);

-- Seed Idempoten Baris Default (dijalankan sebelum trigger agar Fresh DB bersih dari log noise)
INSERT INTO company_profiles (id, business_name, created_by, modify_by)
VALUES ('company_default', 'AgriTech Smart Farm', 'migration-admin-p1', 'migration-admin-p1')
ON CONFLICT (id) DO NOTHING;

-- ============================================================================
-- 2. Pemasangan Trigger Audit Trail pada company_profiles (Modul 'COMPANY')
-- ============================================================================
DROP TRIGGER IF EXISTS trg_audit_company_profiles ON company_profiles;
CREATE TRIGGER trg_audit_company_profiles
    AFTER INSERT OR UPDATE OR DELETE ON company_profiles
    FOR EACH ROW EXECUTE FUNCTION fn_record_audit_log('COMPANY');

-- ============================================================================
-- 3. Registrasi Idempoten Modul /masters/company (Existing DB Only — Fresh-DB Safe)
-- ============================================================================
DO $$
DECLARE
    v_master_group_id  VARCHAR(50);
    v_company_mod_id   VARCHAR(50);
    r_admin            RECORD;
BEGIN
    -- Guard Fresh DB: Hanya jalankan jika roles sudah terisi agar seeder.rs tidak ter-skip
    IF EXISTS (SELECT 1 FROM roles) THEN
        SELECT id INTO v_master_group_id
        FROM system_module_groups
        WHERE LOWER(TRIM(name)) IN ('master data', 'masters', 'master')
        ORDER BY created_at ASC
        LIMIT 1;

        IF v_master_group_id IS NULL THEN
            v_master_group_id := 'grp_master_data';
            INSERT INTO system_module_groups (id, name, icon, is_active, created_by, modify_by)
            VALUES (v_master_group_id, 'Master Data', 'LuDatabase', TRUE, 'migration-admin-p1', 'migration-admin-p1')
            ON CONFLICT (id) DO NOTHING;
        END IF;

        SELECT id INTO v_company_mod_id
        FROM system_modules
        WHERE LOWER(TRIM(path)) IN ('/masters/company', '/masters/company-profile')
        LIMIT 1;

        IF v_company_mod_id IS NULL THEN
            v_company_mod_id := 'mod_masters_company';
            INSERT INTO system_modules (
                id, group_id, parent_id, name, path, icon, is_active, created_by, modify_by
            ) VALUES (
                v_company_mod_id, v_master_group_id, NULL,
                'Identitas Usaha', '/masters/company', 'LuBuilding2',
                TRUE, 'migration-admin-p1', 'migration-admin-p1'
            )
            ON CONFLICT (id) DO NOTHING;
        ELSE
            UPDATE system_modules
            SET group_id = v_master_group_id,
                name = 'Identitas Usaha',
                path = '/masters/company',
                icon = 'LuBuilding2',
                is_active = TRUE,
                modify_at = CURRENT_TIMESTAMP,
                modify_by = 'migration-admin-p1'
            WHERE id = v_company_mod_id;
        END IF;

        -- Grant Full Permissions ke ADMINISTRATOR / SUPER ADMIN
        FOR r_admin IN
            SELECT id FROM roles WHERE UPPER(TRIM(name)) IN ('ADMINISTRATOR', 'SUPER ADMIN')
        LOOP
            INSERT INTO role_module_permissions (
                id, role_id, module_group_id, module_id,
                can_create, can_read, can_update, can_delete, created_by, modify_by
            ) VALUES (
                'perm_cmp_' || LEFT(r_admin.id, 36), r_admin.id, v_master_group_id, v_company_mod_id,
                TRUE, TRUE, TRUE, TRUE, 'migration-admin-p1', 'migration-admin-p1'
            )
            ON CONFLICT (role_id, module_group_id, module_id) DO NOTHING;
        END LOOP;
    END IF;
END $$;
