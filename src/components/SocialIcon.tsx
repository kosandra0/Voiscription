// The logos of the four accounts in the About page: the supplied PNG files, shown whole (never cropped or stretched).
import github from "../assets/social/github.png";
import instagram from "../assets/social/instagram.png";
import telegram from "../assets/social/telegram.png";
import discord from "../assets/social/discord.png";

const SOURCES = { github, instagram, telegram, discord } as const;

export type Brand = keyof typeof SOURCES;

export function SocialIcon({ brand, size = 26 }: { brand: Brand; size?: number }) {
  return <img className="social-icon" src={SOURCES[brand]} width={size} height={size} alt="" aria-hidden draggable={false} />;
}
