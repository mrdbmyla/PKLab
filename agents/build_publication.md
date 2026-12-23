# Construire et publier (lire avant un build)

- Construire seulement depuis le code commité dans `C:\pkmn\github`. Avant : lister les fichiers de `app/`, `data/` et `pklab.html` qui diffèrent de HEAD ou n'y sont pas suivis (travail en cours), les copier dans `_archive/…/avant_build_<sha>`, les remplacer par la version HEAD (ou les retirer s'ils ne sont pas suivis), construire, puis les remettre et vérifier qu'ils sont identiques à la copie.
- Exe (toujours de zéro) : `cd C:\pkmn\app`, supprimer `build`, `python -m PyInstaller PKLab.spec --noconfirm` → `app\dist\PKLab.exe`.
- Copier l'exe d'abord dans `C:\pkmn\_3dstest\exe_*` ; dans `C:\pkmn\FINAL` seulement si le PKLab de l'utilisateur est fermé et qu'il le demande. Noter chemin + sha256 court dans `PROGRESSION.md`.
- Après chaque nouvel exe construit et testé (demande de l'utilisateur, 23/12) : `node C:\pkmn\envoi_exe.js C:\pkmn\_3dstest\exe_<version>\PKLab.exe` l'envoie par LocalSend à l'ordi principal (l'unique favori du LocalSend de ce PC). L'exe seulement, jamais l'AppImage. Réussi = ligne `ENVOYÉ` et code 0 ; sinon le dire à l'utilisateur, garder l'exe ici et relancer la même commande quand LocalSend est ouvert là-bas. Le script lit en mémoire la clé du LocalSend de ce PC (accord de l'utilisateur) : ne jamais l'afficher ni la copier.
- Publier : monter `APP_VERSION` (`app/paths.py`), reconstruire, préparer la release ; l'utilisateur pousse et publie. L'action GitHub « VirusTotal du site » met le site à jour.
- Fichiers du site modifiés : les recopier dans `C:\pkmn\github\docs` et `C:\pkmn\site_pklab`.
- Traductions : lignes `FR<TAB>cible` dans `data/i18n_en_ui.tsv` / `i18n_es_ui.tsv` (CRLF), puis `python app/build_i18n.py C:/pkmn/_pokeapi_csv`.
