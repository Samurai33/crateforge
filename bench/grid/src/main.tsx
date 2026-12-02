import { createRoot } from 'react-dom/client';
import { App } from './App';
import './styles.css';

const root = document.getElementById('root');
if (root === null) {
  throw new Error('#root element missing from index.html');
}
// No StrictMode: its double render would distort frame times the production app never sees.
createRoot(root).render(<App />);
