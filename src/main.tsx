import { QueryClientProvider } from '@tanstack/react-query';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import { applyTheme, applyZoom, useUi } from './app/store';
import './lib/i18n';
import { queryClient } from './lib/queryClient';
import './styles/index.css';

applyTheme(useUi.getState().theme);
applyZoom(useUi.getState().zoom);

const root = document.getElementById('root');
if (root === null) {
  throw new Error('#root element missing from index.html');
}

createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
