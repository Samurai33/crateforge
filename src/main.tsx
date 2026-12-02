import { QueryClientProvider } from '@tanstack/react-query';
import { StrictMode } from 'react';
import { I18nProvider } from 'react-aria-components';
import { createRoot } from 'react-dom/client';
import { useTranslation } from 'react-i18next';

import { App } from './app/App';
import { applyTheme, applyZoom, useUi } from './app/store';
import './lib/i18n';
import { queryClient } from './lib/queryClient';
import './styles/index.css';

applyTheme(useUi.getState().theme);
applyZoom(useUi.getState().zoom);

/** React Aria's built-in strings (drag handles, DnD announcements) follow the app language. */
function Root() {
  const { i18n } = useTranslation();
  return (
    <I18nProvider locale={i18n.resolvedLanguage ?? 'en'}>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </I18nProvider>
  );
}

const root = document.getElementById('root');
if (root === null) {
  throw new Error('#root element missing from index.html');
}

createRoot(root).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
