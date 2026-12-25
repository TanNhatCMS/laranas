import { usePage } from '@inertiajs/react';
import AreaListing from '../../components/AreaListing';
import { attemptColumns, teamAttemptColumns, type AttemptRow } from '../../components/loginAttempts';
import { NO_TEAM_MESSAGE } from '../../lib/team';
import type { SharedProps } from '../../types/models';

/** Lần đăng nhập của thành viên nhóm (chỉ đọc). Địa chỉ IP chỉ admin thấy. */
export default function LoginAttempts({ no_team = false }: { no_team?: boolean }) {
    const { props } = usePage<SharedProps>();
    return (
        <AreaListing<AttemptRow>
            soft
            title="Lần đăng nhập đáng ngờ (quản lý)"
            endpoint="/api/v1/manager/login-attempts"
            dataKey="attempts"
            columns={props.auth.role === 'admin' ? attemptColumns : teamAttemptColumns}
            emptyText={no_team ? NO_TEAM_MESSAGE : 'Chưa có lần đăng nhập nào.'}
        />
    );
}
