import { AppstoreOutlined, CheckOutlined, InfoCircleOutlined, UnorderedListOutlined } from '@ant-design/icons';
import { Tooltip } from 'antd';
import type { ViewMode } from '../../lib/browser/viewPrefs';

const OPTIONS: { value: ViewMode; label: string; shortcut: string; icon: React.ReactNode }[] = [
    { value: 'list', label: 'Bố cục dạng danh sách', shortcut: 'L', icon: <UnorderedListOutlined /> },
    { value: 'grid', label: 'Bố cục dạng lưới', shortcut: 'G', icon: <AppstoreOutlined /> },
];

/** Drive-style pill: list and grid halves, the active one tinted with a check mark. */
export default function ViewToggle({ view, onChange }: { view: ViewMode; onChange: (view: ViewMode) => void }) {
    return (
        <div role="group" aria-label="Bố cục" className="flex h-8 overflow-hidden rounded-full border border-gray-500">
            {OPTIONS.map((option, index) => {
                const active = view === option.value;
                return (
                    <Tooltip key={option.value} title={`${option.label} (Alt+V sau đó là ${option.shortcut})`}>
                        <button
                            type="button"
                            aria-label={option.label}
                            aria-pressed={active}
                            onClick={() => onChange(option.value)}
                            className={`flex w-14 items-center justify-center gap-1 text-sm ${
                                index > 0 ? 'border-l border-gray-500' : ''
                            } ${active ? 'bg-[#c2e7ff] text-[#001d35]' : 'bg-white text-gray-700 hover:bg-gray-100'}`}
                        >
                            {active && <CheckOutlined className="text-xs" />}
                            {option.icon}
                        </button>
                    </Tooltip>
                );
            })}
        </div>
    );
}

/** The ⓘ button next to the toggle: shows or hides the details panel. */
export function DetailsButton({ active, onClick }: { active: boolean; onClick: () => void }) {
    return (
        <Tooltip title={`${active ? 'Ẩn chi tiết' : 'Xem chi tiết'} (Alt+V sau đó là D)`}>
            <button
                type="button"
                aria-label={active ? 'Ẩn chi tiết' : 'Xem chi tiết'}
                aria-pressed={active}
                onClick={onClick}
                className={`flex h-9 w-9 items-center justify-center rounded-full text-lg ${
                    active ? 'bg-[#c2e7ff] text-[#001d35]' : 'text-gray-700 hover:bg-gray-100'
                }`}
            >
                <InfoCircleOutlined />
            </button>
        </Tooltip>
    );
}

/**
 * Alt+V then L or G switches the layout, Alt+V then D toggles the details panel (as in Drive). Returns the next
 * pending state: `true` right after Alt+V, `false` once a follow-up key was handled or ignored.
 */
export function viewShortcut(
    event: Pick<KeyboardEvent, 'key' | 'altKey' | 'ctrlKey' | 'metaKey'>,
    pending: boolean,
): { pending: boolean; view?: ViewMode; details?: boolean } {
    const key = event.key.toLowerCase();
    if (event.altKey && !event.ctrlKey && !event.metaKey && key === 'v') return { pending: true };
    if (!pending) return { pending: false };
    if (key === 'l') return { pending: false, view: 'list' };
    if (key === 'g') return { pending: false, view: 'grid' };
    if (key === 'd') return { pending: false, details: true };
    return { pending: false };
}
