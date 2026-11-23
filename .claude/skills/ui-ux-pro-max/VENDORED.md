Copie de `.claude/skills/ui-ux-pro-max` depuis
https://github.com/nextlevelbuilder/ui-ux-pro-max-skill (licence MIT, voir LICENSE),
commit 281e4537afb11333ac9947783779aaf314ebfbf2 (2026-11-23).

Seule modification : `${CLAUDE_PLUGIN_ROOT}/` retiré des chemins de SKILL.md,
pour que les commandes marchent depuis la racine de ce dépôt.

Scripts relus avant import : Python standard uniquement, aucun accès réseau,
aucun sous-processus ; ils n'écrivent que dans un dossier de sortie ou un
fichier temporaire.
