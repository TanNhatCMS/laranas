import { Alert, Button, Checkbox, Popconfirm, Select, Tag } from 'antd';
import { useState } from 'react';
import AreaListing, { formatTime, type Column } from '../../components/AreaListing';
import { apiPost } from '../../lib/api';
import { NO_TEAM_MESSAGE } from '../../lib/team';

interface ShareLinkRow {
    id: number;
    shareable_type: string;
    shareable_id: number;
    item_name?: string | null;
    drive_name?: string | null;
    item_trashed?: boolean;
    role: string;
    expires_at?: string | null;
    block_download: boolean;
    created_by: number;
    revoked_at?: string | null;
    created_at?: string;
    creator?: { name: string; username: string };
}

function StatusTag({ link }: { link: ShareLinkRow }) {
    if (link.revoked_at) return <Tag>Đã thu hồi</Tag>;
    if (link.expires_at && new Date(link.expires_at).getTime() <= Date.now()) return <Tag color="warning">Hết hạn</Tag>;
    // Mở lại được khi mục được khôi phục, nên vẫn thu hồi được.
    if (link.item_trashed) return <Tag color="warning">Mục trong thùng rác</Tag>;
    return <Tag color="success">Đang hoạt động</Tag>;
}

const columns: Column<ShareLinkRow>[] = [
    { header: 'ID', cell: (r) => r.id },
    { header: 'Mục chia sẻ', cell: (r) => r.item_name ?? '—' },
    { header: 'Drive', cell: (r) => r.drive_name ?? '—' },
    { header: 'Người tạo', cell: (r) => (r.creator ? `${r.creator.name} (${r.creator.username})` : r.created_by) },
    { header: 'Loại', cell: (r) => (r.shareable_type === 'folder' ? 'Thư mục' : 'Tệp') },
    { header: 'Quyền', cell: (r) => r.role },
    { header: 'Hết hạn', cell: (r) => (r.expires_at ? formatTime(r.expires_at) : 'Không có hạn') },
    { header: 'Trạng thái', cell: (r) => <StatusTag link={r} /> },
    { header: 'Tạo lúc', cell: (r) => formatTime(r.created_at) },
];

/** Quản lý xem và thu hồi liên kết trong các drive của nhóm, bất kể ai tạo; admin làm được với mọi liên kết. */
export default function ManagerShareLinks({ no_team = false }: { no_team?: boolean }) {
    const [revoked, setRevoked] = useState('');
    const [noExpiry, setNoExpiry] = useState(false);
    const [selected, setSelected] = useState<number[]>([]);
    const [refreshKey, setRefreshKey] = useState(0);
    const [saving, setSaving] = useState(false);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');

    async function revoke(ids: number[]) {
        setNotice('');
        setError('');
        setSaving(true);
        try {
            const res = await apiPost('/api/v1/manager/share-links/revoke', { ids });
            if (res.success) {
                setNotice(res.message ?? 'Đã thu hồi liên kết.');
                setRefreshKey((k) => k + 1);
            } else {
                setError(res.message ?? 'Không thu hồi được liên kết.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không thu hồi được liên kết.');
        } finally {
            setSaving(false);
        }
    }

    const actions: Column<ShareLinkRow> = {
        header: 'Thao tác',
        cell: (r) =>
            r.revoked_at ? null : (
                <Popconfirm
                    title={`Thu hồi liên kết #${r.id}? Người đang giữ liên kết sẽ không mở được nữa.`}
                    okText="Thu hồi"
                    cancelText="Hủy"
                    okButtonProps={{ danger: true }}
                    onConfirm={() => void revoke([r.id])}
                >
                    <Button size="small" danger disabled={saving}>
                        Thu hồi
                    </Button>
                </Popconfirm>
            ),
    };

    return (
        <AreaListing<ShareLinkRow>
            soft
            title="Liên kết chia sẻ (quản lý)"
            endpoint="/api/v1/manager/share-links"
            dataKey="share_links"
            columns={[...columns, actions]}
            params={{
                include: 'creator',
                'filter[revoked]': revoked || undefined,
                'filter[no_expiry]': noExpiry ? 'true' : undefined,
            }}
            refreshKey={refreshKey}
            selection={{
                selected,
                onChange: setSelected,
                isSelectable: (r) => !saving && !r.revoked_at,
                label: (r) => `Chọn liên kết #${r.id}`,
            }}
            toolbar={
                <>
                    <Select
                        aria-label="Lọc theo trạng thái"
                        value={revoked}
                        onChange={setRevoked}
                        style={{ width: 180 }}
                        options={[
                            { value: '', label: 'Tất cả' },
                            { value: 'false', label: 'Chưa thu hồi' },
                            { value: 'true', label: 'Đã thu hồi' },
                        ]}
                    />
                    <Checkbox checked={noExpiry} onChange={(e) => setNoExpiry(e.target.checked)}>
                        Chỉ liên kết không có hạn
                    </Checkbox>
                    <Popconfirm
                        title={`Thu hồi ${selected.length} liên kết đã chọn? Người đang giữ liên kết sẽ không mở được nữa.`}
                        okText="Thu hồi tất cả"
                        cancelText="Hủy"
                        okButtonProps={{ danger: true }}
                        disabled={selected.length === 0 || saving}
                        onConfirm={() => void revoke(selected)}
                    >
                        <Button danger loading={saving} disabled={selected.length === 0}>
                            Thu hồi đã chọn ({selected.length})
                        </Button>
                    </Popconfirm>
                    {notice && <Alert type="success" showIcon title={notice} />}
                    {error && <Alert type="error" showIcon title={error} />}
                </>
            }
            emptyText={no_team ? NO_TEAM_MESSAGE : 'Không có liên kết chia sẻ nào.'}
        />
    );
}
