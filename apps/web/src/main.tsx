import '@fontsource-variable/gabarito/wght.css';
import './styles.css';
import { createRoot } from 'react-dom/client';
import { App } from './App.tsx';
import { DropClient } from './lib/client.ts';

createRoot(document.getElementById('root')!).render(<App client={new DropClient()} />);
