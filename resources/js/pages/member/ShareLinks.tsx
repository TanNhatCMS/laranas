import AreaListing, { formatTime, type Column } from '../../components/AreaListing';
import { Tag } from 'antd';

interface ShareLinkRow {
    id: number;
    shareable_type: string;
    shareable_id: number;
    role: string;
    expires_at?: string | null;
    block_download: boolean;
    revoked_at?: string | null;
    created_at?: string;
}

const columns: Column<ShareLinkRow>[] = [
    { header: 'ID', cell: (r) => r.id },
    { header: 'Loại', cell: (r) => (r.shareable_type === 'folder' ? 'Thư mục' : 'Tệp') },
    { header: 'Quyền', cell: (r) => r.role },
    { header: 'Chặn tải xuống', cell: (r) => (r.block_download ? 'Có' : 'Không') },
    { header: 'Hết hạn', cell: (r) => formatTime(r.expires_at) },
    {
        header: 'Trạng thái',
        cell: (r) => (
            <Tag color={r.revoked_at ? 'default' : 'success'}>{r.revoked_at ? 'Đã thu hồi' : 'Đang hoạt động'}</Tag>
        ),
    },
    { header: 'Tạo lúc', cell: (r) => formatTime(r.created_at) },
];

/** Liên kết chia sẻ của chính người dùng. */
export default function ShareLinks() {
    return (
        <AreaListing<ShareLinkRow>
            soft
            title="Liên kết chia sẻ của tôi"
            endpoint="/api/v1/share-links"
            dataKey="share_links"
            columns={columns}
            emptyText="Bạn chưa tạo liên kết chia sẻ nào."
        />
    );
}
