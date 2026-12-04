import { useEffect, useState } from 'react';
import { apiPost, convertBytes } from '../lib/api';

interface Usage {
    used_bytes: number;
    quota_bytes: number;
}

/** Usage ratio in [0, 100]; 0 when the quota is unset or zero. */
export function usagePercent(used: number, quota: number): number {
    if (!(quota > 0)) return 0;
    return Math.min(100, Math.max(0, Math.round((used / quota) * 100)));
}

export default function StorageMeter() {
    const [usage, setUsage] = useState<Usage | null>(null);

    useEffect(() => {
        let alive = true;
        apiPost<Usage>('/api/v1/storage/usage')
            .then((res) => {
                if (alive && res.success && res.data) setUsage(res.data);
            })
            .catch(() => undefined);
        return () => {
            alive = false;
        };
    }, []);

    if (!usage) return null;
    const percent = usagePercent(usage.used_bytes, usage.quota_bytes);
    return (
        <div className="hidden w-40 text-xs text-gray-600 lg:block" data-testid="storage-meter">
            <div
                role="progressbar"
                aria-label="Dung lượng đã dùng"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={percent}
                className="h-1.5 w-full overflow-hidden rounded bg-gray-200"
            >
                <div
                    className={`h-full ${percent >= 90 ? 'bg-red-500' : 'bg-blue-600'}`}
                    style={{ width: `${percent}%` }}
                />
            </div>
            <span>
                {convertBytes(usage.used_bytes)} / {usage.quota_bytes > 0 ? convertBytes(usage.quota_bytes) : '∞'}
            </span>
        </div>
    );
}
