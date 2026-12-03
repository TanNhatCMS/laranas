import type { EmptyStateContent } from './browserTypes';

/** Title and description per page (Requirement 18.20). */
export const EMPTY_STATES = {
    home: { title: 'This folder is empty', description: 'Upload files or create a folder to get started.' },
    starred: { title: 'No starred items', description: 'Star files and folders to find them here quickly.' },
    recent: { title: 'No recent files', description: 'Files you open or upload will appear here.' },
    shared: { title: 'Nothing shared with you', description: 'Items other people share with you will appear here.' },
    trash: { title: 'Trash is empty', description: 'Deleted items stay here until you restore or remove them.' },
    search: { title: 'No results', description: 'Try a different search term or clear the filters.' },
} satisfies Record<string, EmptyStateContent>;

export type EmptyStatePage = keyof typeof EMPTY_STATES;

interface EmptyStateProps {
    page?: EmptyStatePage;
    /** Overrides the per-page text. */
    content?: EmptyStateContent;
}

export default function EmptyState({ page = 'home', content }: EmptyStateProps) {
    const { title, description } = content ?? EMPTY_STATES[page];
    return (
        <div className="flex flex-col items-center justify-center py-16 text-center" data-testid="empty-state">
            <p className="text-lg font-medium text-gray-700">{title}</p>
            <p className="mt-1 text-sm text-gray-500">{description}</p>
        </div>
    );
}
