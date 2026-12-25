import { useState } from 'react';
import { Input, Select } from 'antd';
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
                    <Input
                        value={userId}
                        onChange={(e) => setUserId(e.target.value)}
                        placeholder="ID người dùng"
                        inputMode="numeric"
                        style={{ width: 200 }}
                    />
                    <Select
                        aria-label="Lọc theo trạng thái chặn"
                        value={blocked}
                        onChange={setBlocked}
                        style={{ width: 170 }}
                        options={[
                            { value: '', label: 'Tất cả' },
                            { value: 'true', label: 'Bị chặn' },
                            { value: 'false', label: 'Không bị chặn' },
                        ]}
                    />
                </>
            }
            emptyText="Chưa có lần đăng nhập nào."
        />
    );
}
