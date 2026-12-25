import { formatTime, type Column } from './AreaListing';

export interface AttemptRow {
    id: number | string;
    user_id: number | null;
    ip_address?: string | null;
    score?: number | null;
    blocked: boolean;
    created_at?: string | null;
}

const ipColumn: Column<AttemptRow> = { header: 'Địa chỉ IP', cell: (r) => r.ip_address ?? '—' };

export const attemptColumns: Column<AttemptRow>[] = [
    { header: 'ID', cell: (r) => r.id },
    { header: 'Người dùng', cell: (r) => r.user_id ?? '—' },
    ipColumn,
    { header: 'Điểm rủi ro', cell: (r) => r.score ?? '—' },
    { header: 'Bị chặn', cell: (r) => (r.blocked ? 'Có' : 'Không') },
    { header: 'Thời gian', cell: (r) => formatTime(r.created_at) },
];

/** For managers: the API sends them no IP address. */
export const teamAttemptColumns = attemptColumns.filter((column) => column !== ipColumn);
