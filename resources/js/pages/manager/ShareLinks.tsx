import { useState } from 'react';
import AreaListing, { formatTime, type Column } from '../../components/AreaListing';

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

/** Xem toàn bộ liên kết chia sẻ (chỉ đọc). */
export default function ManagerShareLinks() {
    const [revoked, setRevoked] = useState('');
    return (
        <AreaListing<ShareLinkRow>
            title="Liên kết chia sẻ (quản lý)"
            endpoint="/api/v1/manager/share-links"
            dataKey="share_links"
            columns={columns}
            params={{ include: 'creator', 'filter[revoked]': revoked || undefined }}
            toolbar={
                <select
                    aria-label="Lọc theo trạng thái"
                    value={revoked}
                    onChange={(e) => setRevoked(e.target.value)}
                    className="rounded-md border border-gray-300 px-2 py-1 text-sm"
                >
                    <option value="">Tất cả</option>
                    <option value="false">Đang hoạt động</option>
                    <option value="true">Đã thu hồi</option>
                </select>
            }
            emptyText="Không có liên kết chia sẻ nào."
        />
    );
}
