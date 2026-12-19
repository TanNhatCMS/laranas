import AreaListing from '../../components/AreaListing';
import { attemptColumns, type AttemptRow } from '../../components/loginAttempts';

/** Các lần đăng nhập của mọi người dùng (chỉ đọc). */
export default function LoginAttempts() {
    return (
        <AreaListing<AttemptRow>
            soft
            title="Lần đăng nhập đáng ngờ (quản lý)"
            endpoint="/api/v1/manager/login-attempts"
            dataKey="attempts"
            columns={attemptColumns}
            emptyText="Chưa có lần đăng nhập nào."
        />
    );
}
