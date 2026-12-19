import React from "react";

interface HeroBannerProps {
  tone?: "accent" | "warn" | "quiet";
  icon: React.ReactNode;
  title: string;
  subtitle: string;
  action?: React.ReactNode;
}

export const HeroBanner: React.FC<HeroBannerProps> = ({
  tone = "accent",
  icon,
  title,
  subtitle,
  action,
}) => {
  const cls = tone === "accent" ? "hero" : `hero ${tone}`;
  return (
    <div className={cls}>
      <div className="hero-ico">{icon}</div>
      <div className="hero-txt">
        <b>{title}</b>
        <span>{subtitle}</span>
      </div>
      {action}
    </div>
  );
};
