import { Copy, Inbox, Library, ListMusic, RefreshCw, Wand2 } from 'lucide-react';
import type { ReactNode } from 'react';
import { Header, ListBox, ListBoxItem, ListBoxSection, type Selection } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi, type View } from '../../app/store';

const ITEM =
  'flex min-h-7 cursor-default items-center gap-2 rounded-md px-2 text-fg outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg data-[selected]:font-semibold';

function Item({ id, icon, label }: { id: View; icon: ReactNode; label: string }) {
  return (
    <ListBoxItem id={id} textValue={label} className={ITEM}>
      {icon}
      {label}
    </ListBoxItem>
  );
}

/** Left navigation (UX.md §4). Keyboard: arrows move, Enter/Space selects (RAC ListBox). */
export function Sidebar() {
  const { t } = useTranslation();
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const onSelectionChange = (keys: Selection) => {
    const [key] = keys === 'all' ? [] : [...keys];
    if (typeof key === 'string') {
      setView(key as View);
    }
  };
  const header = 'px-2 pt-4 pb-1 font-semibold text-fg-muted text-xs uppercase tracking-wide';
  return (
    <nav aria-label={t('nav.label')} className="h-full overflow-auto border-border border-r bg-surface p-2">
      <ListBox
        aria-label={t('nav.views')}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={[view]}
        onSelectionChange={onSelectionChange}
        className="flex flex-col gap-0.5 outline-none"
      >
        <ListBoxSection aria-label={t('nav.libraryGroup')}>
          <Item id="library" icon={<Library aria-hidden="true" size={16} />} label={t('nav.library')} />
          <Item id="incoming" icon={<Inbox aria-hidden="true" size={16} />} label={t('nav.incoming')} />
        </ListBoxSection>
        <ListBoxSection>
          <Header className={header}>{t('nav.tools')}</Header>
          <Item id="quickFixes" icon={<Wand2 aria-hidden="true" size={16} />} label={t('nav.quickFixes')} />
          <Item id="duplicates" icon={<Copy aria-hidden="true" size={16} />} label={t('nav.duplicates')} />
          <Item id="sync" icon={<RefreshCw aria-hidden="true" size={16} />} label={t('nav.sync')} />
        </ListBoxSection>
      </ListBox>
      <h2 className={header}>{t('nav.playlists')}</h2>
      <p className="flex items-center gap-2 px-2 text-fg-muted">
        <ListMusic aria-hidden="true" size={16} />
        {t('nav.noPlaylists')}
      </p>
    </nav>
  );
}
