import { CloudOutlined, FileOutlined, GlobalOutlined, HddOutlined, SafetyOutlined } from '@ant-design/icons';

/** Noi luu tru chia theo nhom; `kind` la loai ket noi gui len API. */
const GROUPS = [
    { label: 'Máy chủ', storages: [{ kind: 'local', label: 'Thư mục trên máy chủ', Icon: HddOutlined }] },
    {
        label: 'Cloud',
        storages: [
            { kind: 'amazon_s3', label: 'Amazon S3', Icon: CloudOutlined },
            { kind: 's3_compatible', label: 'S3 Compatible', Icon: CloudOutlined },
            { kind: 'r2', label: 'Cloudflare R2', Icon: CloudOutlined },
            { kind: 'idrive_e2', label: 'IDrive e2', Icon: CloudOutlined },
            { kind: 'rustfs', label: 'RustFS', Icon: CloudOutlined },
        ],
    },
    {
        label: 'NAS',
        storages: [
            { kind: 'webdav', label: 'WebDAV', Icon: GlobalOutlined },
            { kind: 'sftp', label: 'SFTP', Icon: SafetyOutlined },
            { kind: 'ftp', label: 'FTP', Icon: FileOutlined },
        ],
    },
];

/** Doi nhom thi chon luon muc dau cua nhom do, de cac o ben duoi luon khop voi bang. */
export default function StoragePicker({ value, onChange }: { value: string; onChange: (kind: string) => void }) {
    const active = GROUPS.find((group) => group.storages.some(({ kind }) => kind === value)) ?? GROUPS[0];
    return (
        <div className="storage-picker">
            <div className="storage-groups" role="group" aria-label="Nhóm lưu trữ">
                {GROUPS.map((group) => (
                    <button
                        key={group.label}
                        type="button"
                        aria-pressed={group === active}
                        onClick={() => group !== active && onChange(group.storages[0].kind)}
                        className="storage-group"
                    >
                        {group.label}
                    </button>
                ))}
            </div>
            <div className="storage-grid" role="radiogroup" aria-label="Lưu trữ">
                {active.storages.map(({ kind, label, Icon }) => (
                    <label key={kind} className="storage-tile">
                        <input
                            type="radio"
                            name="storage"
                            className="sr-only"
                            checked={kind === value}
                            onChange={() => onChange(kind)}
                        />
                        <Icon aria-hidden />
                        {label}
                    </label>
                ))}
            </div>
        </div>
    );
}
