import { usePage } from '@inertiajs/react';
import { Button, Popconfirm } from 'antd';
import { useState } from 'react';
import AreaListing, { formatTime, type Column } from '../../components/AreaListing';
import { apiPost } from '../../lib/api';
import { NO_TEAM_MESSAGE } from '../../lib/team';
import type { SharedProps } from '../../types/models';

interface ShareLinkRow {
    id: number;
    shareable_type: string;
    shareable_id: number;
    role: string;
    expires_at?: string | null;
    block_download: boolean;
    created_by: number;
    revoked_at?: string | null;
    created_at?: string;
    creator?: { name: string; username: string };
}

const columns: Column<ShareLinkRow>[] = [
    { header: 'ID', cell: (r) => r.id },
    { header: 'Người tạo', cell: (r) => (r.creator ? `${r.creator.name} (${r.creator.username})` : r.created_by) },
    { header: 'Loại', cell: (r) => (r.shareable_type === 'folder' ? 'Thư mục' : 'Tệp') },
    { header: 'Quyền', cell: (r) => r.role },
    { header: 'Hết hạn', cell: (r) => formatTime(r.expires_at) },
    { header: 'Trạng thái', cell: (r) => (r.revoked_at ? 'Đã thu hồi' : 'Đang hoạt động') },
    { header: 'Tạo lúc', cell: (r) => formatTime(r.created_at) },
];

/** Quản lý xem liên kết trong các drive của nhóm; admin xem tất cả và thu hồi được liên kết của bất kỳ ai. */
export default function ManagerShareLinks({ no_team = false }: { no_team?: boolean }) {
    const { props } = usePage<SharedProps>();
    const isAdmin = props.auth.role === 'admin';
    const [revoked, setRevoked] = useState('');
    const [refreshKey, setRefreshKey] = useState(0);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');

    async function revoke(link: ShareLinkRow) {
        setNotice('');
        setError('');
        try {
            const res = await apiPost('/api/v1/share-links/revoke', { id: link.id });
            if (res.success) {
                setNotice('Đã thu hồi liên kết chia sẻ.');
                setRefreshKey((k) => k + 1);
            } else {
                setError(res.message ?? 'Không thu hồi được liên kết.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không thu hồi được liên kết.');
        }
    }

    const allColumns: Column<ShareLinkRow>[] = isAdmin
        ? [
              ...columns,
              {
                  header: 'Thao tác',
                  cell: (r) =>
                      r.revoked_at ? null : (
                          <Popconfirm
                              title={`Thu hồi liên kết #${r.id}? Người đang giữ liên kết sẽ không mở được nữa.`}
                              okText="Thu hồi"
                              cancelText="Hủy"
                              okButtonProps={{ danger: true }}
                              onConfirm={() => void revoke(r)}
                          >
                              <Button size="small" danger>
                                  Thu hồi
                              </Button>
                          </Popconfirm>
                      ),
              },
          ]
        : columns;

    return (
        <AreaListing<ShareLinkRow>
            soft
            title="Liên kết chia sẻ (quản lý)"
            endpoint="/api/v1/manager/share-links"
            dataKey="share_links"
            columns={allColumns}
            params={{ include: 'creator', 'filter[revoked]': revoked || undefined }}
            refreshKey={refreshKey}
            toolbar={
                <>
                    <select
                        aria-label="Lọc theo trạng thái"
                        value={revoked}
                        onChange={(e) => setRevoked(e.target.value)}
                        className="soft-input"
                    >
                        <option value="">Tất cả</option>
                        <option value="false">Đang hoạt động</option>
                        <option value="true">Đã thu hồi</option>
                    </select>
                    {notice && (
                        <span role="status" className="notice" data-tone="success">
                            {notice}
                        </span>
                    )}
                    {error && (
                        <span role="alert" className="notice" data-tone="danger">
                            {error}
                        </span>
                    )}
                </>
            }
            emptyText={no_team ? NO_TEAM_MESSAGE : 'Không có liên kết chia sẻ nào.'}
        />
    );
}
