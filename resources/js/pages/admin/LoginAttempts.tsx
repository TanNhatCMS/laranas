import { useState } from 'react';
import AreaListing from '../../components/AreaListing';
import { attemptColumns, type AttemptRow } from '../../components/loginAttempts';

/** Các lần đăng nhập, lọc theo người dùng và trạng thái chặn. */
export default function LoginAttempts() {
    const [userId, setUserId] = useState('');
    const [blocked, setBlocked] = useState('');
    return (
        <AreaListing<AttemptRow>
            soft
            title="Lần đăng nhập đáng ngờ (admin)"
            endpoint="/api/v1/admin/login-attempts"
            dataKey="attempts"
            columns={attemptColumns}
            params={{ 'filter[user_id]': userId.trim() || undefined, 'filter[blocked]': blocked || undefined }}
            toolbar={
                <>
                    <input
                        value={userId}
                        onChange={(e) => setUserId(e.target.value)}
                        placeholder="ID người dùng"
                        inputMode="numeric"
                        className="rounded-md border border-gray-300 px-3 py-1 text-sm"
                    />
                    <select
                        aria-label="Lọc theo trạng thái chặn"
                        value={blocked}
                        onChange={(e) => setBlocked(e.target.value)}
                        className="rounded-md border border-gray-300 px-2 py-1 text-sm"
                    >
                        <option value="">Tất cả</option>
                        <option value="true">Bị chặn</option>
                        <option value="false">Không bị chặn</option>
                    </select>
                </>
            }
            emptyText="Chưa có lần đăng nhập nào."
        />
    );
}
