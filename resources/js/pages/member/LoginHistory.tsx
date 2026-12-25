import AreaListing from '../../components/AreaListing';
import { attemptColumns, type AttemptRow } from '../../components/loginAttempts';

/** Lịch sử đăng nhập của chính người dùng; `highlight_attempt` chỉ có khi liên kết đã ký còn hiệu lực. */
export default function LoginHistory({ highlight_attempt }: { highlight_attempt?: number | string | null }) {
    return (
        <AreaListing<AttemptRow>
            soft
            title="Lịch sử đăng nhập"
            endpoint="/api/v1/security/logins"
            dataKey="attempts"
            columns={attemptColumns}
            highlightId={highlight_attempt ?? undefined}
            emptyText="Chưa có lần đăng nhập nào."
        />
    );
}
