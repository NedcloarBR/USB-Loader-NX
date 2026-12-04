import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { useI18n } from "../i18n/i18n";
import { Dialog } from "./dialog";

const REPO = "https://github.com/NedcloarBR/USB-Loader-NX";

/** Who and what the app owes: the projects it follows, the data it shows and what it is built with. */
const CREDITS: { name: string; url: string; text: string }[] = [
	{
		name: "USB Loader GX",
		url: "https://github.com/wiidev/usbloadergx",
		text: "About.Credit.UsbLoaderGx",
	},
	{
		name: "Wii Backup Manager",
		url: "https://www.wiibackupmanager.co.uk",
		text: "About.Credit.Wbm",
	},
	{
		name: "GameTDB",
		url: "https://www.gametdb.com",
		text: "About.Credit.GameTdb",
	},
	{
		name: "nsz",
		url: "https://github.com/nicoboss/nsz",
		text: "About.Credit.Nsz",
	},
	{
		name: "Tauri, React, zstd, RustCrypto, Figtree",
		url: "https://tauri.app",
		text: "About.Credit.BuiltWith",
	},
];

function Link({ url, children }: { url: string; children: React.ReactNode }) {
	return (
		<button
			type="button"
			className="link"
			title={url}
			onClick={() => openUrl(url).catch(() => undefined)}
		>
			{children}
		</button>
	);
}

export function AboutDialog({ onClose }: { onClose: () => void }) {
	const { t } = useI18n();
	const [version, setVersion] = useState("");
	useEffect(() => {
		getVersion()
			.then(setVersion)
			.catch(() => undefined);
	}, []);

	return (
		<Dialog
			title={t("About.Title")}
			onClose={onClose}
			actions={
				<button type="button" className="primary" onClick={onClose}>
					{t("Dialog.Ok")}
				</button>
			}
		>
			<div className="about-head">
				<img src="/icon.svg" alt="" width={48} height={48} />
				<span className="about-name">
					<strong>{t("App.Title")}</strong>
					{version && (
						<span className="muted">
							{t("About.Version", { VERSION: version })}
						</span>
					)}
				</span>
			</div>
			<p>{t("About.Summary")}</p>
			<p className="about-links">
				<Link url={REPO}>{t("About.Project")}</Link>
				<Link url={`${REPO}/issues/new/choose`}>{t("About.Report")}</Link>
				<Link url={`${REPO}/releases`}>{t("About.Releases")}</Link>
			</p>

			<h3 className="about-section">{t("About.Credits")}</h3>
			<ul className="about-credits">
				{CREDITS.map((credit) => (
					<li key={credit.name}>
						<Link url={credit.url}>{credit.name}</Link>
						<span className="muted">{t(credit.text)}</span>
					</li>
				))}
			</ul>

			<h3 className="about-section">{t("About.LicenseTitle")}</h3>
			<p className="muted">{t("About.License")}</p>
			<ul className="about-notes">
				{(["Own", "Keys", "Trademark"] as const).map((key) => (
					<li key={key} className="muted">
						{t(`About.Legal.${key}`)}
					</li>
				))}
			</ul>
		</Dialog>
	);
}
