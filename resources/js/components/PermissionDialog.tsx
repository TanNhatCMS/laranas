import type { Folder } from '../types/models';
import AccessPanel from './access/AccessPanel';

/** Quyền của từng người trên một thư mục; máy chủ quyết định ai được xem và đổi. */
export default function PermissionDialog({
    folder,
    onBack,
    onChanged,
}: {
    folder: Folder;
    onBack: () => void;
    onChanged?: () => void;
}) {
    return (
        <section aria-label="Quyền thư mục">
            <h1 className="mb-3 text-lg font-semibold">Quyền thư mục: {folder.name}</h1>
            <AccessPanel type="folder" id={folder.id} onChanged={onChanged} />
            <button type="button" onClick={onBack} className="mt-4 rounded-md bg-gray-200 px-3 py-1.5 text-sm">
                Quay lại
            </button>
        </section>
    );
}
