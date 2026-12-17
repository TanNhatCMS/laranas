import { useState } from 'react';
import AreaListing, { formatTime, type Column } from '../../components/AreaListing';

interface UserRow {
    id: number;
    name: string;
    username: string;
    created_at?: string | null;
}

const columns: Column<UserRow>[] = [
    { header: 'ID', cell: (r) => r.id },
    { header: 'Họ tên', cell: (r) => r.name },
    { header: 'Username', cell: (r) => r.username },
    { header: 'Tạo lúc', cell: (r) => formatTime(r.created_at) },
];

/** Danh sách người dùng có lọc và sắp xếp (chỉ admin). */
export default function Users() {
    const [name, setName] = useState('');
    const [sort, setSort] = useState('-created_at');
    return (
        <AreaListing<UserRow>
            soft
            title="Người dùng"
            endpoint="/api/v1/admin/users"
            dataKey="users"
            columns={columns}
            params={{ 'filter[name]': name.trim() || undefined, sort }}
            toolbar={
                <>
                    <input
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="Tìm theo tên…"
                        className="rounded-md border border-gray-300 px-3 py-1 text-sm"
                    />
                    <select
                        aria-label="Sắp xếp"
                        value={sort}
                        onChange={(e) => setSort(e.target.value)}
                        className="rounded-md border border-gray-300 px-2 py-1 text-sm"
                    >
                        <option value="-created_at">Mới nhất</option>
                        <option value="created_at">Cũ nhất</option>
                        <option value="name">Tên A-Z</option>
                        <option value="-name">Tên Z-A</option>
                    </select>
                </>
            }
            emptyText="Không có người dùng nào."
        />
    );
}
