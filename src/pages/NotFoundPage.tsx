import { useNavigate } from '@tanstack/react-router';
import { IconArrowLeft } from '@tabler/icons-react';

export function NotFoundPage() {
  const navigate = useNavigate();
  return (
    <div className="bot-missing app-page">
      <div className="bot-missing-art">404</div>
      <h2>这里什么都没有</h2>
      <p>页面可能已被移动，或者地址不太对。</p>
      <button type="button" className="btn btn-ink" onClick={() => void navigate({ to: '/bots' })}>
        <IconArrowLeft size={16} /> 返回 Bots
      </button>
    </div>
  );
}
