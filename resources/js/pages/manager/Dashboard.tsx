import RoleDashboardPage from '../../components/dashboard/RoleDashboardPage';
import { NO_TEAM_MESSAGE } from '../../lib/team';

export default function ManagerDashboard({ no_team = false }: { no_team?: boolean }) {
    return (
        <RoleDashboardPage
            admin
            view="manager"
            title="Bảng điều khiển nhóm"
            description="Hoạt động, chia sẻ và đăng nhập của nhóm."
            notice={no_team ? NO_TEAM_MESSAGE : undefined}
        />
    );
}
