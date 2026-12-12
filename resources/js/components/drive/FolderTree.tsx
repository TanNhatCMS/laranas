import { CaretDownOutlined, CaretRightOutlined, FolderFilled } from '@ant-design/icons';
import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';

export interface TreeFolder {
    id: number;
    name: string;
}

function folderList(value: unknown): TreeFolder[] {
    if (Array.isArray(value)) return value as TreeFolder[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: TreeFolder[] }).data;
    }
    return [];
}

interface NodeProps {
    folder: TreeFolder;
    depth: number;
    currentFolderId?: number | null;
    onOpen: (id: number) => void;
}

function TreeNode({ folder, depth, currentFolderId, onOpen }: NodeProps) {
    const [expanded, setExpanded] = useState(false);
    const [children, setChildren] = useState<TreeFolder[] | null>(null);

    async function toggle() {
        const next = !expanded;
        setExpanded(next);
        if (next && children === null) {
            const res = await apiPost<{ folders: { children?: TreeFolder[] } }>('/api/v1/folders', {
                id: folder.id,
            }).catch(() => null);
            setChildren(res?.success ? (res.data?.folders.children ?? []) : []);
        }
    }

    const selected = currentFolderId === folder.id;
    return (
        <li>
            <div
                className={`flex h-8 items-center rounded-full pr-3 text-sm ${
                    selected ? 'bg-blue-100 font-semibold text-blue-900' : 'text-gray-700 hover:bg-gray-200'
                }`}
                style={{ paddingLeft: 8 + depth * 14 }}
            >
                <button
                    type="button"
                    onClick={() => void toggle()}
                    aria-label={`${expanded ? 'Thu gọn' : 'Mở rộng'} ${folder.name}`}
                    aria-expanded={expanded}
                    className="flex h-6 w-6 shrink-0 items-center justify-center text-[10px] text-gray-500"
                >
                    {expanded ? <CaretDownOutlined /> : <CaretRightOutlined />}
                </button>
                <button
                    type="button"
                    onClick={() => onOpen(folder.id)}
                    className="flex min-w-0 flex-1 items-center gap-3 text-left"
                    aria-current={selected ? 'page' : undefined}
                >
                    <FolderFilled className="text-gray-600" />
                    <span className="truncate">{folder.name}</span>
                </button>
            </div>
            {expanded && children && children.length > 0 && (
                <ul>
                    {children.map((child) => (
                        <TreeNode
                            key={child.id}
                            folder={child}
                            depth={depth + 1}
                            currentFolderId={currentFolderId}
                            onOpen={onOpen}
                        />
                    ))}
                </ul>
            )}
        </li>
    );
}

/** Folder tree under "Drive của tôi": top-level folders first, children loaded when a branch is expanded. */
export default function FolderTree({
    currentFolderId,
    onOpen,
}: {
    currentFolderId?: number | null;
    onOpen?: (id: number) => void;
}) {
    const [roots, setRoots] = useState<TreeFolder[]>([]);
    useEffect(() => {
        let alive = true;
        apiPost<{ folders: unknown }>('/api/v1/auth/my-folder', {})
            .then((res) => {
                if (alive && res.success) setRoots(folderList(res.data?.folders));
            })
            .catch(() => undefined);
        return () => {
            alive = false;
        };
    }, []);

    const open = onOpen ?? ((id: number) => router.visit(`/my-drive?folder=${id}`));
    if (roots.length === 0) return null;
    return (
        <ul aria-label="Cây thư mục">
            {roots.map((folder) => (
                <TreeNode key={folder.id} folder={folder} depth={1} currentFolderId={currentFolderId} onOpen={open} />
            ))}
        </ul>
    );
}
