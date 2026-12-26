//! Langues de l'interface. Le français écrit dans le code sert de clé ; les
//! autres viennent du tableau, dans l'ordre anglais, allemand, italien, espagnol.
//! L'allemand suit l'usage suisse, sans « ß ».

use serde::{Deserialize, Serialize};
use std::{
    fmt::{Display, Write},
    sync::atomic::{AtomicU8, Ordering::Relaxed},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Fr,
    En,
    De,
    It,
    Es,
}

impl Lang {
    /// Chaque langue sous son propre nom.
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Fr, "Français"),
        (Self::En, "English"),
        (Self::De, "Deutsch"),
        (Self::It, "Italiano"),
        (Self::Es, "Español"),
    ];

    /// Celle du système, sinon l'anglais.
    pub fn system() -> Self {
        Self::from_tag(&system_tag())
    }

    fn from_tag(tag: &str) -> Self {
        match tag.get(..2).unwrap_or_default().to_lowercase().as_str() {
            "fr" => Self::Fr,
            "de" => Self::De,
            "it" => Self::It,
            "es" => Self::Es,
            _ => Self::En,
        }
    }
}

#[cfg(windows)]
fn system_tag() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

#[cfg(not(windows))]
fn system_tag() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok()).unwrap_or_default()
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(l: Lang) {
    CURRENT.store(l as u8, Relaxed);
}

/// Traduit un texte du code. Sans traduction, le français reste.
pub fn tr(key: &'static str) -> &'static str {
    let i = CURRENT.load(Relaxed) as usize;
    if i == 0 {
        return key;
    }
    TABLE.iter().find(|(k, _)| *k == key).map_or(key, |(_, t)| t[i - 1])
}

/// Remplace chaque `{}` par la valeur suivante.
pub fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut parts = text.split("{}");
    out.push_str(parts.next().unwrap_or_default());
    for (i, part) in parts.enumerate() {
        if let Some(v) = values.get(i) {
            let _ = write!(out, "{v}");
        }
        out.push_str(part);
    }
    out
}

/// `t!("texte")`, ou `t!("texte {}", valeur)`.
macro_rules! t {
    ($k:literal) => { $crate::lang::tr($k) };
    ($k:literal, $($v:expr),+ $(,)?) => { $crate::lang::fill($crate::lang::tr($k), &[$(&$v),+]) };
}

const TABLE: &[(&str, [&str; 4])] = &[
    ("Classique", ["Classic", "Klassisch", "Classico", "Clásico"]),
    ("Paroles seules", ["Lyrics only", "Nur Text", "Solo testo", "Solo letra"]),
    ("Karaoké", ["Karaoke", "Karaoke", "Karaoke", "Karaoke"]),
    ("Géant", ["Giant", "Riesig", "Gigante", "Gigante"]),
    ("Cinéma", ["Cinema", "Kino", "Cinema", "Cine"]),
    ("Style des paroles", ["Lyrics style", "Songtext-Stil", "Stile del testo", "Estilo de la letra"]),
    ("Animation", ["Animation", "Animation", "Animazione", "Animación"]),
    ("Balayage", ["Sweep", "Verlauf", "Scorrimento", "Barrido"]),
    ("Rebond", ["Bounce", "Hüpfen", "Rimbalzo", "Rebote"]),
    ("Vague", ["Wave", "Welle", "Onda", "Onda"]),
    ("Néon", ["Neon", "Neon", "Neon", "Neón"]),
    ("Machine à écrire", ["Typewriter", "Schreibmaschine", "Macchina da scrivere", "Máquina de escribir"]),
    ("Sobre", ["Plain", "Schlicht", "Sobria", "Sobria"]),
    ("Taille du texte", ["Text size", "Textgrösse", "Dimensione del testo", "Tamaño del texto"]),
    ("Petite", ["Small", "Klein", "Piccola", "Pequeño"]),
    ("Moyenne", ["Medium", "Mittel", "Media", "Mediano"]),
    ("Grande", ["Large", "Gross", "Grande", "Grande"]),
    ("Alignement", ["Alignment", "Ausrichtung", "Allineamento", "Alineación"]),
    ("À gauche", ["Left", "Links", "A sinistra", "A la izquierda"]),
    ("Au centre", ["Center", "Zentriert", "Al centro", "Centrada"]),
    ("À droite", ["Right", "Rechts", "A destra", "A la derecha"]),
    ("Pochette", ["Cover", "Cover", "Copertina", "Carátula"]),
    ("Masquer", ["Hide", "Ausblenden", "Nascondi", "Ocultar"]),
    ("À suivre", ["Up next", "Als Nächstes", "A seguire", "A continuación"]),
    ("Morceau en cours", ["Now playing", "Aktueller Titel", "Brano in corso", "Canción actual"]),
    ("Retour", ["Back", "Zurück", "Indietro", "Atrás"]),
    ("Avancer", ["Forward", "Vorwärts", "Avanti", "Adelante"]),
    (
        "Logo qui bat avec la musique",
        [
            "Logo beats with the music",
            "Logo schlägt zur Musik",
            "Logo a ritmo di musica",
            "Logo al ritmo de la música",
        ],
    ),
    (
        "Il suit le son du PC pendant la lecture. Rien n'est enregistré.",
        [
            "Follows your PC's sound during playback. Nothing is recorded.",
            "Folgt während der Wiedergabe dem Ton des PCs. Nichts wird aufgezeichnet.",
            "Segue l'audio del PC durante la riproduzione. Nulla viene registrato.",
            "Sigue el sonido del PC durante la reproducción. No se graba nada.",
        ],
    ),
    (
        "Fondu entre les morceaux",
        [
            "Fade between songs",
            "Überblendung zwischen Titeln",
            "Dissolvenza tra i brani",
            "Fundido entre canciones",
        ],
    ),
    (
        "Baisse le son à la fin d'un morceau et le remonte au début du suivant.",
        [
            "Lowers the sound at the end of a song and raises it at the start of the next.",
            "Senkt den Ton am Ende eines Titels und hebt ihn am Anfang des nächsten.",
            "Abbassa l'audio alla fine di un brano e lo rialza all'inizio del successivo.",
            "Baja el sonido al final de una canción y lo sube al inicio de la siguiente.",
        ],
    ),
    (
        "La fin d'un morceau se mêle au début du suivant.",
        [
            "The end of a song blends into the start of the next.",
            "Das Ende eines Titels geht in den Anfang des nächsten über.",
            "La fine di un brano si fonde con l'inizio del successivo.",
            "El final de una canción se mezcla con el inicio de la siguiente.",
        ],
    ),
    ("Aucun", ["None", "Keine", "Nessuna", "Ninguno"]),
    (
        "Taille de l'affichage",
        ["Display size", "Anzeigegrösse", "Dimensione dell'interfaccia", "Tamaño de la interfaz"],
    ),
    (
        "Pour toute l'appli. Aussi avec Ctrl + ou -.",
        [
            "For the whole app. Also with Ctrl + or -.",
            "Für die ganze App. Auch mit Strg + oder -.",
            "Per tutta l'app. Anche con Ctrl + o -.",
            "Para toda la app. También con Ctrl + o -.",
        ],
    ),
    ("Réduire", ["Minimize", "Minimieren", "Riduci a icona", "Minimizar"]),
    ("Agrandir", ["Maximize", "Maximieren", "Ingrandisci", "Maximizar"]),
    ("Rétablir", ["Restore", "Wiederherstellen", "Ripristina", "Restaurar"]),
    ("Accueil", ["Home", "Start", "Home", "Inicio"]),
    ("Rechercher", ["Search", "Suchen", "Cerca", "Buscar"]),
    ("Titres likés", ["Liked songs", "Lieblingssongs", "Brani preferiti", "Canciones que te gustan"]),
    ("Ta musique", ["Your music", "Deine Musik", "La tua musica", "Tu música"]),
    ("Chargement…", ["Loading…", "Lädt…", "Caricamento…", "Cargando…"]),
    ("Thèmes", ["Themes", "Themes", "Temi", "Temas"]),
    ("Réglages", ["Settings", "Optionen", "Impostazioni", "Ajustes"]),
    (
        "Impossible de charger cette liste.",
        [
            "This list couldn't be loaded.",
            "Diese Liste konnte nicht geladen werden.",
            "Impossibile caricare questa lista.",
            "No se ha podido cargar esta lista.",
        ],
    ),
    (
        "Rien ici pour l'instant.",
        ["Nothing here yet.", "Hier ist noch nichts.", "Ancora niente qui.", "Aún no hay nada aquí."],
    ),
    ("{} titre · {}", ["{} song · {}", "{} Titel · {}", "{} brano · {}", "{} canción · {}"]),
    ("{} titres · {}", ["{} songs · {}", "{} Titel · {}", "{} brani · {}", "{} canciones · {}"]),
    ("Réessayer", ["Try again", "Nochmal versuchen", "Riprova", "Reintentar"]),
    ("Lire", ["Play", "Abspielen", "Riproduci", "Reproducir"]),
    ("Aléatoire", ["Shuffle", "Zufällig", "Casuale", "Aleatorio"]),
    (
        "Un titre, un artiste, un album",
        [
            "A song, an artist, an album",
            "Ein Titel, ein Artist, ein Album",
            "Un brano, un artista, un album",
            "Una canción, un artista, un álbum",
        ],
    ),
    ("Recherche…", ["Searching…", "Suche…", "Ricerca…", "Buscando…"]),
    (
        "La recherche a échoué.",
        [
            "The search failed.",
            "Die Suche ist fehlgeschlagen.",
            "La ricerca non è riuscita.",
            "La búsqueda ha fallado.",
        ],
    ),
    (
        "Aucun titre pour « {} ». Vérifie l'orthographe.",
        [
            "No songs for “{}”. Check the spelling.",
            "Keine Titel für „{}“. Prüfe die Schreibweise.",
            "Nessun brano per «{}». Controlla l'ortografia.",
            "No hay canciones para «{}». Revisa la ortografía.",
        ],
    ),
    ("Recherche : {}", ["Search: {}", "Suche: {}", "Ricerca: {}", "Búsqueda: {}"]),
    (
        "« {} » ajouté à la file.",
        [
            "“{}” added to the queue.",
            "„{}“ zur Warteschlange hinzugefügt.",
            "«{}» aggiunto alla coda.",
            "«{}» añadida a la cola.",
        ],
    ),
    ("Ajouter à la file", ["Add to queue", "Zur Warteschlange", "Aggiungi alla coda", "Añadir a la cola"]),
    ("Voir l'album", ["Go to album", "Zum Album", "Vai all'album", "Ir al álbum"]),
    ("Voir l'artiste", ["Go to artist", "Zum Artist", "Vai all'artista", "Ir al artista"]),
    ("Copier le lien", ["Copy link", "Link kopieren", "Copia link", "Copiar enlace"]),
    (
        "Connexion à Spotify…",
        [
            "Connecting to Spotify…",
            "Verbindung mit Spotify…",
            "Connessione a Spotify…",
            "Conectando con Spotify…",
        ],
    ),
    (
        "Termine la connexion dans ton navigateur.",
        [
            "Finish signing in with your browser.",
            "Schliesse die Anmeldung im Browser ab.",
            "Completa l'accesso nel browser.",
            "Termina de iniciar sesión en el navegador.",
        ],
    ),
    ("Annuler", ["Cancel", "Abbrechen", "Annulla", "Cancelar"]),
    (
        "Spotify, repensé, redesigné, et plus optimisé. Il faut un compte Premium.",
        [
            "Spotify, rethought, redesigned and better optimized. Requires a Premium account.",
            "Spotify, neu gedacht, neu gestaltet und besser optimiert. Premium-Konto nötig.",
            "Spotify, ripensato, ridisegnato e più ottimizzato. Serve un account Premium.",
            "Spotify, repensado, rediseñado y más optimizado. Necesitas una cuenta Premium.",
        ],
    ),
    (
        "Se connecter avec Spotify",
        ["Sign in with Spotify", "Mit Spotify anmelden", "Accedi con Spotify", "Iniciar sesión con Spotify"],
    ),
    ("Neutre", ["Flat", "Neutral", "Neutro", "Neutro"]),
    ("Basses", ["Bass", "Bass", "Bassi", "Graves"]),
    ("Voix", ["Vocals", "Stimme", "Voce", "Voces"]),
    ("Aigus", ["Treble", "Höhen", "Acuti", "Agudos"]),
    ("Soirée", ["Party", "Party", "Festa", "Fiesta"]),
    ("Nuit", ["Night", "Nacht", "Notte", "Noche"]),
    ("File d'attente", ["Queue", "Warteschlange", "Coda", "Cola"]),
    (
        "Rien à suivre. Ajoute un titre avec + depuis une liste.",
        [
            "Nothing up next. Add a song with + from any list.",
            "Nichts in der Warteschlange. Füge in einer Liste mit + einen Titel hinzu.",
            "Niente in coda. Aggiungi un brano con + da una lista.",
            "No hay nada a continuación. Añade una canción con + desde una lista.",
        ],
    ),
    ("Ajoutés par toi", ["Added by you", "Von dir hinzugefügt", "Aggiunti da te", "Añadidas por ti"]),
    (
        "À suivre dans {}",
        ["Up next from {}", "Als Nächstes aus {}", "Prossimi da {}", "A continuación de {}"],
    ),
    ("Égaliseur", ["Equalizer", "Equalizer", "Equalizzatore", "Ecualizador"]),
    (
        "Soloist gère le son lui-même : l'égaliseur ne marche qu'avec le moteur intégré.",
        [
            "Soloist handles the sound itself: the equalizer only works with the built-in engine.",
            "Soloist steuert den Klang selbst: Der Equalizer funktioniert nur mit der eingebauten Engine.",
            "Soloist gestisce l'audio da solo: l'equalizzatore funziona solo con il motore integrato.",
            "Soloist gestiona el sonido por su cuenta: el ecualizador solo funciona con el motor integrado.",
        ],
    ),
    ("Activé", ["On", "An", "Attivo", "Activado"]),
    ("Désactivé", ["Off", "Aus", "Disattivo", "Desactivado"]),
    (
        "Retirer de la file",
        ["Remove from queue", "Aus der Warteschlange entfernen", "Rimuovi dalla coda", "Quitar de la cola"],
    ),
    ("Paroles", ["Lyrics", "Songtext", "Testi", "Letra"]),
    (
        "Rien en lecture",
        ["Nothing playing", "Keine Wiedergabe", "Nessuna riproduzione", "Nada en reproducción"],
    ),
    ("Lecture aléatoire", ["Shuffle", "Zufallswiedergabe", "Riproduzione casuale", "Reproducción aleatoria"]),
    ("Précédent", ["Previous", "Zurück", "Precedente", "Anterior"]),
    ("Pause", ["Pause", "Pause", "Pausa", "Pausa"]),
    ("Lecture", ["Playback", "Wiedergabe", "Riproduzione", "Reproducción"]),
    ("Suivant", ["Next", "Weiter", "Successivo", "Siguiente"]),
    ("Répéter la liste", ["Repeat list", "Liste wiederholen", "Ripeti lista", "Repetir la lista"]),
    ("Répéter ce titre", ["Repeat this song", "Titel wiederholen", "Ripeti brano", "Repetir esta canción"]),
    ("Ne plus répéter", ["Stop repeating", "Nicht wiederholen", "Non ripetere", "No repetir"]),
    ("Rétablir le son", ["Unmute", "Ton an", "Riattiva audio", "Activar el sonido"]),
    ("Volume : {} %", ["Volume: {}%", "Lautstärke: {} %", "Volume: {}%", "Volumen: {} %"]),
    ("Couper le son", ["Mute", "Stumm", "Disattiva audio", "Silenciar"]),
    ("Apparence", ["Appearance", "Darstellung", "Aspetto", "Apariencia"]),
    ("Langue", ["Language", "Sprache", "Lingua", "Idioma"]),
    (
        "Couleurs de la pochette en cours",
        [
            "Colors from the current cover",
            "Farben des aktuellen Covers",
            "Colori della copertina attuale",
            "Colores de la carátula actual",
        ],
    ),
    ("Thème", ["Theme", "Theme", "Tema", "Tema"]),
    ("Choisir", ["Choose", "Wählen", "Scegli", "Elegir"]),
    ("Couleur du fond", ["Background color", "Hintergrundfarbe", "Colore di sfondo", "Color de fondo"]),
    (
        "Teinte tirée de la pochette en cours.",
        [
            "Tint taken from the current cover.",
            "Farbton aus dem aktuellen Cover.",
            "Tinta presa dalla copertina attuale.",
            "Tono tomado de la carátula actual.",
        ],
    ),
    ("Aucune", ["None", "Keine", "Nessuno", "Ninguno"]),
    ("Discrète", ["Subtle", "Dezent", "Discreto", "Discreto"]),
    ("Vive", ["Vivid", "Kräftig", "Vivace", "Vivo"]),
    (
        "Flou, fond mouvant et lumière dans les paroles. À couper si ton PC peine.",
        [
            "Blur, moving background and light in the lyrics. Turn off if your PC struggles.",
            "Unschärfe, bewegter Hintergrund und Licht im Songtext. Ausschalten, wenn dein PC ruckelt.",
            "Sfocatura, sfondo in movimento e luce nei testi. Disattivalo se il PC fatica.",
            "Desenfoque, fondo en movimiento y luz en la letra. Desactívalo si tu PC va lento.",
        ],
    ),
    ("Paroles animées", ["Animated lyrics", "Animierter Songtext", "Testi animati", "Letra animada"]),
    (
        "Quand la base n'a que les lignes, devine le rythme des mots. C'est approximatif.",
        [
            "When only line timings exist, guesses the rhythm of the words. It's approximate.",
            "Wenn nur Zeilenzeiten vorliegen, wird der Rhythmus der Wörter geschätzt. Nur ungefähr.",
            "Se ci sono solo i tempi delle righe, stima il ritmo delle parole. È approssimativo.",
            "Cuando solo hay tiempos por línea, estima el ritmo de las palabras. Es aproximado.",
        ],
    ),
    (
        "Estimer le mot à mot",
        [
            "Estimate word timing",
            "Wort-Timing schätzen",
            "Stima parola per parola",
            "Estimar palabra por palabra",
        ],
    ),
    (
        "Rien à installer, avec égaliseur. Non officiel : Spotify le refuse sur certains comptes.",
        [
            "Nothing to install, with equalizer. Unofficial: Spotify blocks it on some accounts.",
            "Ohne Installation, mit Equalizer. Inoffiziell: Spotify blockiert sie bei manchen Konten.",
            "Niente da installare, con equalizzatore. Non ufficiale: Spotify lo rifiuta su alcuni account.",
            "Nada que instalar, con ecualizador. No oficial: Spotify lo rechaza en algunas cuentas.",
        ],
    ),
    (
        "Le lecteur officiel de Spotify. À installer à part, sans égaliseur.",
        [
            "Spotify's official player. Installed separately, no equalizer.",
            "Der offizielle Player von Spotify. Separat zu installieren, ohne Equalizer.",
            "Il lettore ufficiale di Spotify. Da installare a parte, senza equalizzatore.",
            "El reproductor oficial de Spotify. Se instala aparte, sin ecualizador.",
        ],
    ),
    ("Moteur", ["Engine", "Engine", "Motore", "Motor"]),
    ("Intégré", ["Built-in", "Eingebaut", "Integrato", "Integrado"]),
    ("Qualité", ["Quality", "Qualität", "Qualità", "Calidad"]),
    (
        "Volume égal entre les morceaux",
        [
            "Same volume for every song",
            "Gleiche Lautstärke für alle Titel",
            "Stesso volume per tutti i brani",
            "Mismo volumen en todas las canciones",
        ],
    ),
    ("Prêt.", ["Ready.", "Bereit.", "Pronto.", "Listo."]),
    ("Démarrage…", ["Starting…", "Startet…", "Avvio…", "Iniciando…"]),
    ("Téléchargement…", ["Downloading…", "Wird geladen…", "Download in corso…", "Descargando…"]),
    (
        "Il y a un problème.",
        ["There's a problem.", "Es gibt ein Problem.", "C'è un problema.", "Hay un problema."],
    ),
    ("Il reste une étape.", ["One step left.", "Noch ein Schritt.", "Manca un passaggio.", "Falta un paso."]),
    ("Lecteur Soloist", ["Soloist player", "Soloist-Player", "Lettore Soloist", "Reproductor Soloist"]),
    ("Configurer", ["Set up", "Einrichten", "Configura", "Configurar"]),
    (
        "Afficher ce que j'écoute",
        [
            "Show what I'm listening to",
            "Zeigen, was ich höre",
            "Mostra cosa ascolto",
            "Mostrar lo que escucho",
        ],
    ),
    (
        "Titre, artiste et pochette sur ton profil, tant que Discord est ouvert.",
        [
            "Song, artist and cover on your profile while Discord is open.",
            "Titel, Artist und Cover auf deinem Profil, solange Discord offen ist.",
            "Brano, artista e copertina sul tuo profilo finché Discord è aperto.",
            "Canción, artista y carátula en tu perfil mientras Discord esté abierto.",
        ],
    ),
    ("Identifiant d'application", ["Application ID", "Anwendungs-ID", "ID applicazione", "ID de aplicación"]),
    (
        "Crée une application sur le portail Discord : son nom s'affichera après « Écoute ».",
        [
            "Create an application on the Discord portal: its name will show after “Listening to”.",
            "Erstelle eine Anwendung im Discord-Portal: Ihr Name erscheint nach „Hört“.",
            "Crea un'applicazione sul portale Discord: il suo nome apparirà dopo «Ascolta».",
            "Crea una aplicación en el portal de Discord: su nombre aparecerá después de «Escuchando».",
        ],
    ),
    ("Portail", ["Portal", "Portal", "Portale", "Portal"]),
    (
        "Cet identifiant ne contient que des chiffres, 17 ou plus.",
        [
            "This ID is made of digits only, 17 or more.",
            "Diese ID besteht nur aus Ziffern, mindestens 17.",
            "Questo ID contiene solo cifre, 17 o più.",
            "Este ID solo contiene cifras, 17 o más.",
        ],
    ),
    ("Compte", ["Account", "Konto", "Account", "Cuenta"]),
    (
        "Connecté à Spotify",
        ["Signed in to Spotify", "Bei Spotify angemeldet", "Connesso a Spotify", "Conectado a Spotify"],
    ),
    ("Se déconnecter", ["Sign out", "Abmelden", "Esci", "Cerrar sesión"]),
    (
        "Actualiser la bibliothèque",
        ["Refresh library", "Bibliothek aktualisieren", "Aggiorna la libreria", "Actualizar la biblioteca"],
    ),
    (
        "Si tu viens de modifier une playlist ailleurs.",
        [
            "If you've just changed a playlist somewhere else.",
            "Wenn du gerade woanders eine Playlist geändert hast.",
            "Se hai appena modificato una playlist altrove.",
            "Si acabas de modificar una playlist en otro sitio.",
        ],
    ),
    ("Actualiser", ["Refresh", "Aktualisieren", "Aggiorna", "Actualizar"]),
    ("Journal", ["Log", "Protokoll", "Registro", "Registro"]),
    (
        "À joindre si quelque chose ne marche pas.",
        [
            "Send it along if something doesn't work.",
            "Mitschicken, wenn etwas nicht funktioniert.",
            "Da allegare se qualcosa non funziona.",
            "Adjúntalo si algo no funciona.",
        ],
    ),
    ("Ouvrir le dossier", ["Open folder", "Ordner öffnen", "Apri la cartella", "Abrir la carpeta"]),
    (
        "Lueur {}. Projet indépendant, sans lien avec Spotify. Paroles : LRCLIB.",
        [
            "Lueur {}. Independent project, not affiliated with Spotify. Lyrics: LRCLIB.",
            "Lueur {}. Unabhängiges Projekt, nicht mit Spotify verbunden. Songtexte: LRCLIB.",
            "Lueur {}. Progetto indipendente, non affiliato a Spotify. Testi: LRCLIB.",
            "Lueur {}. Proyecto independiente, sin relación con Spotify. Letras: LRCLIB.",
        ],
    ),
    (
        "Projet indépendant, sans lien avec Spotify",
        [
            "Independent project, not affiliated with Spotify",
            "Unabhängiges Projekt, nicht mit Spotify verbunden",
            "Progetto indipendente, non affiliato a Spotify",
            "Proyecto independiente, sin relación con Spotify",
        ],
    ),
    ("C'est prêt", ["All set", "Fertig", "Tutto pronto", "Todo listo"]),
    (
        "Activer la lecture",
        ["Turn on playback", "Wiedergabe aktivieren", "Attiva la riproduzione", "Activar la reproducción"],
    ),
    (
        "Lueur joue maintenant avec Soloist, le lecteur officiel de Spotify.",
        [
            "Lueur now plays through Soloist, Spotify's official player.",
            "Lueur spielt jetzt über Soloist, den offiziellen Player von Spotify.",
            "Ora Lueur suona con Soloist, il lettore ufficiale di Spotify.",
            "Lueur reproduce ahora con Soloist, el reproductor oficial de Spotify.",
        ],
    ),
    (
        "Retour à la musique",
        ["Back to the music", "Zurück zur Musik", "Torna alla musica", "Volver a la música"],
    ),
    (
        "Spotify n'autorise pas ton compte à lire avec le moteur intégré. Son lecteur officiel, Soloist, le remplace. C'est à faire une seule fois.",
        [
            "Spotify doesn't let your account play through the built-in engine. Its official player, Soloist, takes over. You only do this once.",
            "Spotify erlaubt deinem Konto die eingebaute Engine nicht. Der offizielle Player Soloist übernimmt. Das ist nur einmal nötig.",
            "Spotify non permette al tuo account di usare il motore integrato. Lo sostituisce il lettore ufficiale, Soloist. Si fa una volta sola.",
            "Spotify no permite que tu cuenta use el motor integrado. Lo sustituye su reproductor oficial, Soloist. Solo se hace una vez.",
        ],
    ),
    (
        "Installer le lecteur",
        ["Install the player", "Player installieren", "Installa il lettore", "Instalar el reproductor"],
    ),
    (
        "Lueur télécharge Soloist sur le site de Spotify et le range dans son dossier. En l'installant, tu acceptes les conditions d'utilisation de Spotify.",
        [
            "Lueur downloads Soloist from Spotify's site into its own folder. By installing it, you accept Spotify's terms of use.",
            "Lueur lädt Soloist von der Spotify-Website in den eigenen Ordner. Mit der Installation akzeptierst du die Nutzungsbedingungen von Spotify.",
            "Lueur scarica Soloist dal sito di Spotify nella propria cartella. Installandolo accetti le condizioni d'uso di Spotify.",
            "Lueur descarga Soloist del sitio de Spotify en su propia carpeta. Al instalarlo aceptas las condiciones de uso de Spotify.",
        ],
    ),
    (
        "Le téléchargement a échoué : {}. Vérifie ta connexion et réessaie.",
        [
            "The download failed: {}. Check your connection and try again.",
            "Der Download ist fehlgeschlagen: {}. Prüfe deine Verbindung und versuche es nochmal.",
            "Il download non è riuscito: {}. Controlla la connessione e riprova.",
            "La descarga ha fallado: {}. Comprueba tu conexión y reinténtalo.",
        ],
    ),
    (
        "Téléchargement… {} %",
        ["Downloading… {}%", "Wird geladen… {} %", "Download… {}%", "Descargando… {} %"],
    ),
    (
        "Installer Soloist",
        ["Install Soloist", "Soloist installieren", "Installa Soloist", "Instalar Soloist"],
    ),
    (
        "Créer ta clé Spotify",
        [
            "Create your Spotify key",
            "Spotify-Schlüssel erstellen",
            "Crea la tua chiave Spotify",
            "Crear tu clave de Spotify",
        ],
    ),
    (
        "Spotify refuse la clé enregistrée. Crées-en une autre et colle-la ici.",
        [
            "Spotify rejects the saved key. Create another one and paste it here.",
            "Spotify lehnt den gespeicherten Schlüssel ab. Erstelle einen neuen und füge ihn hier ein.",
            "Spotify rifiuta la chiave salvata. Creane un'altra e incollala qui.",
            "Spotify rechaza la clave guardada. Crea otra y pégala aquí.",
        ],
    ),
    (
        "Ouvre la page de Spotify, connecte-toi avec ton compte Premium, crée la clé et copie-la. Elle commence par « spak_ ». Garde-la pour toi.",
        [
            "Open Spotify's page, sign in with your Premium account, create the key and copy it. It starts with “spak_”. Keep it to yourself.",
            "Öffne die Spotify-Seite, melde dich mit deinem Premium-Konto an, erstelle den Schlüssel und kopiere ihn. Er beginnt mit „spak_“. Behalte ihn für dich.",
            "Apri la pagina di Spotify, accedi con il tuo account Premium, crea la chiave e copiala. Inizia con «spak_». Tienila per te.",
            "Abre la página de Spotify, inicia sesión con tu cuenta Premium, crea la clave y cópiala. Empieza por «spak_». No la compartas.",
        ],
    ),
    (
        "Ouvrir la page de Spotify",
        [
            "Open Spotify's page",
            "Spotify-Seite öffnen",
            "Apri la pagina di Spotify",
            "Abrir la página de Spotify",
        ],
    ),
    ("Ta clé", ["Your key", "Dein Schlüssel", "La tua chiave", "Tu clave"]),
    ("Coller", ["Paste", "Einfügen", "Incolla", "Pegar"]),
    ("Valider", ["Confirm", "Bestätigen", "Conferma", "Confirmar"]),
    (
        "Ce n'est pas une clé Soloist : elle doit commencer par « spak_ ».",
        [
            "That's not a Soloist key: it must start with “spak_”.",
            "Das ist kein Soloist-Schlüssel: Er muss mit „spak_“ beginnen.",
            "Non è una chiave Soloist: deve iniziare con «spak_».",
            "No es una clave de Soloist: debe empezar por «spak_».",
        ],
    ),
    (
        "Relier Lueur à ton compte",
        [
            "Link Lueur to your account",
            "Lueur mit deinem Konto verbinden",
            "Collega Lueur al tuo account",
            "Vincular Lueur a tu cuenta",
        ],
    ),
    ("Réinstaller", ["Reinstall", "Neu installieren", "Reinstalla", "Reinstalar"]),
    (
        "J'ouvre Spotify…",
        ["Opening Spotify…", "Spotify wird geöffnet…", "Apro Spotify…", "Abriendo Spotify…"],
    ),
    (
        "Je cherche Lueur dans les appareils…",
        [
            "Looking for Lueur in the devices…",
            "Lueur wird bei den Geräten gesucht…",
            "Cerco Lueur tra i dispositivi…",
            "Buscando Lueur entre los dispositivos…",
        ],
    ),
    (
        "Spotify connecte Lueur…",
        [
            "Spotify is connecting Lueur…",
            "Spotify verbindet Lueur…",
            "Spotify sta collegando Lueur…",
            "Spotify está conectando Lueur…",
        ],
    ),
    (
        "Ne touche à rien, ça prend moins d'une minute.",
        [
            "Hands off for a moment, it takes less than a minute.",
            "Bitte nichts anfassen, es dauert keine Minute.",
            "Non toccare nulla, ci vuole meno di un minuto.",
            "No toques nada, tarda menos de un minuto.",
        ],
    ),
    (
        "Je n'ai pas trouvé le bouton des appareils dans Spotify.",
        [
            "I couldn't find the devices button in Spotify.",
            "Der Geräte-Button in Spotify wurde nicht gefunden.",
            "Non ho trovato il pulsante dei dispositivi in Spotify.",
            "No he encontrado el botón de dispositivos en Spotify.",
        ],
    ),
    (
        "Spotify ne voit pas Lueur pour l'instant.",
        [
            "Spotify can't see Lueur right now.",
            "Spotify sieht Lueur gerade nicht.",
            "Per ora Spotify non vede Lueur.",
            "Spotify no ve Lueur por ahora.",
        ],
    ),
    (
        "Spotify a trouvé Lueur, mais la connexion n'a pas abouti.",
        [
            "Spotify found Lueur, but the connection didn't go through.",
            "Spotify hat Lueur gefunden, aber die Verbindung kam nicht zustande.",
            "Spotify ha trovato Lueur, ma il collegamento non è riuscito.",
            "Spotify ha encontrado Lueur, pero la conexión no se ha completado.",
        ],
    ),
    (
        "Lueur ouvre Spotify sur ce PC et s'y relie tout seul. Tu n'as rien à faire.",
        [
            "Lueur opens Spotify on this PC and links itself. Nothing for you to do.",
            "Lueur öffnet Spotify auf diesem PC und verbindet sich selbst. Du musst nichts tun.",
            "Lueur apre Spotify su questo PC e si collega da solo. Non devi fare nulla.",
            "Lueur abre Spotify en este PC y se vincula solo. No tienes que hacer nada.",
        ],
    ),
    ("Relier Lueur", ["Link Lueur", "Lueur verbinden", "Collega Lueur", "Vincular Lueur"]),
    (
        "Ou fais-le à la main : dans Spotify, clique sur l'icône des appareils, en bas à droite, puis sur « Lueur ».",
        [
            "Or do it by hand: in Spotify, click the devices icon at the bottom right, then “Lueur”.",
            "Oder von Hand: Klicke in Spotify unten rechts auf das Geräte-Symbol und dann auf „Lueur“.",
            "Oppure a mano: in Spotify clicca sull'icona dei dispositivi in basso a destra, poi su «Lueur».",
            "O hazlo a mano: en Spotify, haz clic en el icono de dispositivos, abajo a la derecha, y luego en «Lueur».",
        ],
    ),
    (
        "Dans l'appli Spotify de ton téléphone, sur le même Wi-Fi, touche l'icône des appareils et choisis « Lueur ». Lueur s'occupe de la suite.",
        [
            "In the Spotify app on your phone, on the same Wi-Fi, tap the devices icon and pick “Lueur”. Lueur does the rest.",
            "Tippe in der Spotify-App auf deinem Handy, im selben WLAN, auf das Geräte-Symbol und wähle „Lueur“. Den Rest macht Lueur.",
            "Nell'app Spotify del telefono, sulla stessa rete Wi-Fi, tocca l'icona dei dispositivi e scegli «Lueur». Al resto pensa Lueur.",
            "En la app de Spotify de tu móvil, en la misma red Wi-Fi, toca el icono de dispositivos y elige «Lueur». Lueur se encarga del resto.",
        ],
    ),
    ("Fermer les paroles", ["Close lyrics", "Songtext schliessen", "Chiudi i testi", "Cerrar la letra"]),
    (
        "Quitter le plein écran",
        ["Exit full screen", "Vollbild beenden", "Esci da schermo intero", "Salir de pantalla completa"],
    ),
    ("Plein écran", ["Full screen", "Vollbild", "Schermo intero", "Pantalla completa"]),
    (
        "Lance un morceau pour voir ses paroles.",
        [
            "Play a song to see its lyrics.",
            "Spiele einen Titel ab, um den Songtext zu sehen.",
            "Avvia un brano per vederne il testo.",
            "Reproduce una canción para ver su letra.",
        ],
    ),
    (
        "Recherche des paroles…",
        ["Looking for lyrics…", "Songtext wird gesucht…", "Cerco il testo…", "Buscando la letra…"],
    ),
    (
        "Impossible de charger les paroles. Vérifie ta connexion.",
        [
            "The lyrics couldn't be loaded. Check your connection.",
            "Der Songtext konnte nicht geladen werden. Prüfe deine Verbindung.",
            "Impossibile caricare il testo. Controlla la connessione.",
            "No se ha podido cargar la letra. Comprueba tu conexión.",
        ],
    ),
    (
        "Morceau instrumental.",
        ["Instrumental track.", "Instrumentalstück.", "Brano strumentale.", "Pista instrumental."],
    ),
    (
        "Pas de paroles pour ce morceau.",
        [
            "No lyrics for this song.",
            "Kein Songtext für diesen Titel.",
            "Nessun testo per questo brano.",
            "No hay letra para esta canción.",
        ],
    ),
    (
        "Lien GitHub d'un thème Spicetify",
        [
            "GitHub link to a Spicetify theme",
            "GitHub-Link zu einem Spicetify-Theme",
            "Link GitHub di un tema Spicetify",
            "Enlace de GitHub de un tema Spicetify",
        ],
    ),
    ("Import…", ["Importing…", "Import…", "Importo…", "Importando…"]),
    ("Importer", ["Import", "Importieren", "Importa", "Importar"]),
    (
        "Ou glisse le dossier du thème, ou son color.ini, sur la fenêtre. Lueur en reprend les couleurs ; le CSS et les scripts sont propres à Spotify.",
        [
            "Or drop the theme folder, or its color.ini, onto the window. Lueur takes its colors; CSS and scripts only work in Spotify.",
            "Oder ziehe den Theme-Ordner oder seine color.ini ins Fenster. Lueur übernimmt die Farben; CSS und Skripte funktionieren nur in Spotify.",
            "Oppure trascina sulla finestra la cartella del tema o il suo color.ini. Lueur ne usa i colori; CSS e script valgono solo per Spotify.",
            "O arrastra a la ventana la carpeta del tema o su color.ini. Lueur toma sus colores; el CSS y los scripts son propios de Spotify.",
        ],
    ),
    ("Selon la pochette", ["From the cover", "Nach dem Cover", "Dalla copertina", "Según la carátula"]),
    ("Et aussi", ["More", "Ausserdem", "Altri", "Y además"]),
    (
        "Supprimer ce thème",
        ["Delete this theme", "Theme löschen", "Elimina questo tema", "Eliminar este tema"],
    ),
    (
        "Palettes : spicetify/spicetify-themes, licence MIT.",
        [
            "Palettes: spicetify/spicetify-themes, MIT license.",
            "Paletten: spicetify/spicetify-themes, MIT-Lizenz.",
            "Palette: spicetify/spicetify-themes, licenza MIT.",
            "Paletas: spicetify/spicetify-themes, licencia MIT.",
        ],
    ),
    (
        "Thème « {} » importé.",
        ["Theme “{}” imported.", "Theme „{}“ importiert.", "Tema «{}» importato.", "Tema «{}» importado."],
    ),
    (
        "Import impossible : {}.",
        [
            "Import failed: {}.",
            "Import fehlgeschlagen: {}.",
            "Importazione non riuscita: {}.",
            "No se ha podido importar: {}.",
        ],
    ),
    (
        "C'est bon. Tu peux fermer cet onglet et revenir dans Lueur.",
        [
            "All good. You can close this tab and go back to Lueur.",
            "Alles klar. Du kannst diesen Tab schliessen und zu Lueur zurückkehren.",
            "Tutto a posto. Puoi chiudere questa scheda e tornare a Lueur.",
            "Listo. Puedes cerrar esta pestaña y volver a Lueur.",
        ],
    ),
    ("délai dépassé", ["timed out", "Zeitüberschreitung", "tempo scaduto", "tiempo agotado"]),
    (
        "Spotify est injoignable, nouvel essai en cours.",
        [
            "Spotify can't be reached, trying again.",
            "Spotify ist nicht erreichbar, neuer Versuch läuft.",
            "Spotify non è raggiungibile, nuovo tentativo in corso.",
            "No se puede contactar con Spotify, reintentando.",
        ],
    ),
    (
        "Ce compte n'a pas Spotify Premium.",
        [
            "This account doesn't have Spotify Premium.",
            "Dieses Konto hat kein Spotify Premium.",
            "Questo account non ha Spotify Premium.",
            "Esta cuenta no tiene Spotify Premium.",
        ],
    ),
    (
        "La session a expiré, reconnecte-toi.",
        [
            "Your session has expired, please sign in again.",
            "Die Sitzung ist abgelaufen, melde dich neu an.",
            "La sessione è scaduta, accedi di nuovo.",
            "La sesión ha caducado, vuelve a iniciarla.",
        ],
    ),
    (
        "Connexion refusée par Spotify ({}).",
        [
            "Spotify refused the connection ({}).",
            "Spotify hat die Verbindung abgelehnt ({}).",
            "Connessione rifiutata da Spotify ({}).",
            "Spotify ha rechazado la conexión ({}).",
        ],
    ),
    (
        "Ce compte n'est pas Premium : la lecture ne marchera pas.",
        [
            "This account isn't Premium: playback won't work.",
            "Dieses Konto ist nicht Premium: Die Wiedergabe wird nicht funktionieren.",
            "Questo account non è Premium: la riproduzione non funzionerà.",
            "Esta cuenta no es Premium: la reproducción no funcionará.",
        ],
    ),
    (
        "Impossible de charger tes playlists.",
        [
            "Your playlists couldn't be loaded.",
            "Deine Playlists konnten nicht geladen werden.",
            "Impossibile caricare le tue playlist.",
            "No se han podido cargar tus playlists.",
        ],
    ),
    (
        "Connexion à Spotify en cours, réessaie dans un instant.",
        [
            "Still connecting to Spotify, try again in a moment.",
            "Verbindung mit Spotify läuft, versuche es gleich nochmal.",
            "Connessione a Spotify in corso, riprova tra un attimo.",
            "Conectando con Spotify, reinténtalo en un momento.",
        ],
    ),
    (
        "Plusieurs morceaux de suite sont illisibles. Vérifie ta connexion.",
        [
            "Several songs in a row couldn't be played. Check your connection.",
            "Mehrere Titel hintereinander konnten nicht abgespielt werden. Prüfe deine Verbindung.",
            "Diversi brani di fila non sono riproducibili. Controlla la connessione.",
            "Varias canciones seguidas no se han podido reproducir. Comprueba tu conexión.",
        ],
    ),
    (
        "« {} » n'est pas disponible.",
        [
            "“{}” isn't available.",
            "„{}“ ist nicht verfügbar.",
            "«{}» non è disponibile.",
            "«{}» no está disponible.",
        ],
    ),
    (
        "La lecture est pilotée depuis un autre appareil.",
        [
            "Playback is controlled from another device.",
            "Die Wiedergabe wird von einem anderen Gerät gesteuert.",
            "La riproduzione è controllata da un altro dispositivo.",
            "La reproducción se controla desde otro dispositivo.",
        ],
    ),
    (
        "Aucune sortie audio : branche un casque ou des enceintes.",
        [
            "No audio output: plug in headphones or speakers.",
            "Keine Audioausgabe: Schliesse Kopfhörer oder Lautsprecher an.",
            "Nessuna uscita audio: collega cuffie o casse.",
            "No hay salida de audio: conecta unos auriculares o altavoces.",
        ],
    ),
    (
        "Soloist ne répond pas.",
        [
            "Soloist isn't responding.",
            "Soloist antwortet nicht.",
            "Soloist non risponde.",
            "Soloist no responde.",
        ],
    ),
    (
        "La connexion n'a pas abouti. Réessaie.",
        [
            "Signing in didn't work. Try again.",
            "Die Anmeldung hat nicht geklappt. Versuche es nochmal.",
            "L'accesso non è riuscito. Riprova.",
            "No se ha podido iniciar sesión. Reinténtalo.",
        ],
    ),
    (
        "Clé refusée : {}.",
        ["Key rejected: {}.", "Schlüssel abgelehnt: {}.", "Chiave rifiutata: {}.", "Clave rechazada: {}."],
    ),
    (
        "le serveur a répondu {}",
        [
            "the server answered {}",
            "der Server antwortete {}",
            "il server ha risposto {}",
            "el servidor respondió {}",
        ],
    ),
    (
        "téléchargement interrompu",
        ["download interrupted", "Download unterbrochen", "download interrotto", "descarga interrumpida"],
    ),
    (
        "installation automatique prévue pour Windows seulement",
        [
            "automatic installation only works on Windows",
            "automatische Installation nur unter Windows",
            "installazione automatica solo su Windows",
            "instalación automática solo en Windows",
        ],
    ),
    (
        "archive illisible",
        ["unreadable archive", "Archiv nicht lesbar", "archivio illeggibile", "archivo ilegible"],
    ),
    (
        "soloist.exe absent de l'archive",
        [
            "soloist.exe missing from the archive",
            "soloist.exe fehlt im Archiv",
            "soloist.exe manca nell'archivio",
            "falta soloist.exe en el archivo",
        ],
    ),
    (
        "Soloist est encore ouvert",
        [
            "Soloist is still open",
            "Soloist ist noch geöffnet",
            "Soloist è ancora aperto",
            "Soloist sigue abierto",
        ],
    ),
    (
        "elle n'a pas le bon format",
        [
            "it doesn't have the right format",
            "falsches Format",
            "non ha il formato giusto",
            "no tiene el formato correcto",
        ],
    ),
    (
        "une clé Soloist commence par spak_",
        [
            "a Soloist key starts with spak_",
            "ein Soloist-Schlüssel beginnt mit spak_",
            "una chiave Soloist inizia con spak_",
            "una clave de Soloist empieza por spak_",
        ],
    ),
    (
        "impossible de lancer Soloist",
        [
            "Soloist couldn't be started",
            "Soloist konnte nicht gestartet werden",
            "impossibile avviare Soloist",
            "no se ha podido iniciar Soloist",
        ],
    ),
    (
        "Soloist ne répond pas",
        [
            "Soloist isn't responding",
            "Soloist antwortet nicht",
            "Soloist non risponde",
            "Soloist no responde",
        ],
    ),
    (
        "cette version de Soloist a expiré",
        [
            "this version of Soloist has expired",
            "diese Version von Soloist ist abgelaufen",
            "questa versione di Soloist è scaduta",
            "esta versión de Soloist ha caducado",
        ],
    ),
    (
        "Soloist s'est arrêté (code {}). Vérifie la clé API",
        [
            "Soloist stopped (code {}). Check the API key",
            "Soloist wurde beendet (Code {}). Prüfe den API-Schlüssel",
            "Soloist si è chiuso (codice {}). Controlla la chiave API",
            "Soloist se ha detenido (código {}). Comprueba la clave API",
        ],
    ),
    (
        "Soloist s'est arrêté",
        ["Soloist stopped", "Soloist wurde beendet", "Soloist si è chiuso", "Soloist se ha detenido"],
    ),
    (
        "arrêt au démarrage",
        ["stopped while starting", "beim Start beendet", "chiuso all'avvio", "se detuvo al iniciar"],
    ),
    (
        "Soloist ne démarre pas",
        ["Soloist won't start", "Soloist startet nicht", "Soloist non si avvia", "Soloist no arranca"],
    ),
    (
        "connexion à Soloist perdue",
        [
            "connection to Soloist lost",
            "Verbindung zu Soloist verloren",
            "connessione a Soloist persa",
            "conexión con Soloist perdida",
        ],
    ),
    (
        "ce color.ini ne contient pas de couleurs utilisables",
        [
            "this color.ini has no usable colors",
            "diese color.ini enthält keine brauchbaren Farben",
            "questo color.ini non contiene colori utilizzabili",
            "este color.ini no contiene colores utilizables",
        ],
    ),
    (
        "pas de fichier color.ini ici",
        [
            "no color.ini file here",
            "keine color.ini hier",
            "nessun file color.ini qui",
            "no hay ningún color.ini aquí",
        ],
    ),
    (
        "colle un lien GitHub vers un thème ou un dépôt",
        [
            "paste a GitHub link to a theme or a repository",
            "füge einen GitHub-Link zu einem Theme oder Repository ein",
            "incolla un link GitHub a un tema o a un repository",
            "pega un enlace de GitHub a un tema o repositorio",
        ],
    ),
    (
        "pas de color.ini à cette adresse. Colle le lien du dossier du thème",
        [
            "no color.ini at this address. Paste the link to the theme folder",
            "keine color.ini unter dieser Adresse. Füge den Link zum Theme-Ordner ein",
            "nessun color.ini a questo indirizzo. Incolla il link della cartella del tema",
            "no hay color.ini en esa dirección. Pega el enlace de la carpeta del tema",
        ],
    ),
    ("Installer Lueur", ["Install Lueur", "Lueur installieren", "Installa Lueur", "Instalar Lueur"]),
    (
        "Désinstaller Lueur",
        ["Uninstall Lueur", "Lueur deinstallieren", "Disinstalla Lueur", "Desinstalar Lueur"],
    ),
    (
        "Spotify, repensé,",
        ["Spotify, rethought,", "Spotify, neu gedacht,", "Spotify, ripensato,", "Spotify, repensado,"],
    ),
    ("redesigné,", ["redesigned,", "neu gestaltet", "ridisegnato", "rediseñado"]),
    (
        "et plus optimisé",
        ["and better optimized", "und besser optimiert", "e più ottimizzato", "y más optimizado"],
    ),
    ("Je copie Lueur", ["Copying Lueur", "Lueur wird kopiert", "Copio Lueur", "Copiando Lueur"]),
    (
        "Je pose les raccourcis",
        ["Adding shortcuts", "Verknüpfungen folgen", "Creo i collegamenti", "Creando accesos"],
    ),
    ("Encore un instant", ["Almost there", "Gleich geschafft", "Ancora un attimo", "Ya casi está"]),
    ("Je range tout", ["Tidying up", "Es wird aufgeräumt", "Metto in ordine", "Recogiendo todo"]),
    (
        "Lueur est désinstallé",
        [
            "Lueur is uninstalled",
            "Lueur ist deinstalliert",
            "Lueur è disinstallato",
            "Lueur está desinstalado",
        ],
    ),
    (
        "Ça n'a pas marché",
        ["That didn't work", "Das hat nicht geklappt", "Non ha funzionato", "No ha funcionado"],
    ),
    ("Désinstaller", ["Uninstall", "Deinstallieren", "Disinstalla", "Desinstalar"]),
    ("Mettre à jour", ["Update", "Aktualisieren", "Aggiorna", "Actualizar"]),
    ("Installer", ["Install", "Installieren", "Installa", "Instalar"]),
    (
        "Raccourci sur le Bureau",
        ["Desktop shortcut", "Desktop-Verknüpfung", "Collegamento sul desktop", "Acceso en el escritorio"],
    ),
    (
        "Effacer aussi mes réglages et ma clé",
        [
            "Also erase my settings and key",
            "Auch Einstellungen und Schlüssel löschen",
            "Cancella anche impostazioni e chiave",
            "Borrar también mis ajustes y mi clave",
        ],
    ),
    (
        "Lueur est ouvert, il sera fermé.",
        [
            "Lueur is open, it will be closed.",
            "Lueur ist geöffnet und wird geschlossen.",
            "Lueur è aperto, verrà chiuso.",
            "Lueur está abierto, se cerrará.",
        ],
    ),
    ("Ouvrir Lueur", ["Open Lueur", "Lueur öffnen", "Apri Lueur", "Abrir Lueur"]),
    ("Fermer", ["Close", "Schliessen", "Chiudi", "Cerrar"]),
    (
        "Raison : {}. Ferme Lueur s'il est ouvert, puis réessaie.",
        [
            "Reason: {}. Close Lueur if it's open, then try again.",
            "Grund: {}. Schliesse Lueur, falls es geöffnet ist, und versuche es nochmal.",
            "Motivo: {}. Chiudi Lueur se è aperto, poi riprova.",
            "Motivo: {}. Cierra Lueur si está abierto y reinténtalo.",
        ],
    ),
    (
        "dossier personnel introuvable",
        [
            "personal folder not found",
            "persönlicher Ordner nicht gefunden",
            "cartella personale non trovata",
            "carpeta personal no encontrada",
        ],
    ),
    (
        "l'ancienne version est encore ouverte",
        [
            "the old version is still open",
            "die alte Version ist noch geöffnet",
            "la vecchia versione è ancora aperta",
            "la versión anterior sigue abierta",
        ],
    ),
    (
        "Lueur est encore ouvert",
        ["Lueur is still open", "Lueur ist noch geöffnet", "Lueur è ancora aperto", "Lueur sigue abierto"],
    ),
    (
        "des réglages sont encore utilisés",
        [
            "some settings are still in use",
            "Einstellungen werden noch verwendet",
            "alcune impostazioni sono ancora in uso",
            "algunos ajustes siguen en uso",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Premier texte entre guillemets, avec les mêmes règles que Rust.
    fn literal(code: &str) -> Option<String> {
        let mut c = code.trim_start().strip_prefix('"')?.chars().peekable();
        let mut out = String::new();
        loop {
            match c.next()? {
                '"' => return Some(out),
                '\\' => match c.next()? {
                    '\n' => while c.next_if(|x| x.is_whitespace()).is_some() {},
                    x => out.push(x),
                },
                x => out.push(x),
            }
        }
    }

    fn sources(dir: &str, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(p.to_str().unwrap(), out);
            } else if !p.ends_with("lang.rs") {
                out.push(std::fs::read_to_string(p).unwrap());
            }
        }
    }

    #[test]
    fn every_text_is_translated() {
        let mut files = vec![];
        sources(concat!(env!("CARGO_MANIFEST_DIR"), "/src"), &mut files);
        let known = |k: &str| TABLE.iter().any(|(t, _)| *t == k);
        let mut seen = 0;
        for f in &files {
            for part in f.split("t!(").skip(1) {
                // `format!(` et ses semblables finissent aussi par « t!( ».
                let Some(k) = literal(part) else { continue };
                if f.split(&format!("t!({part}")).next().is_some_and(|b| b.ends_with(char::is_alphanumeric)) {
                    continue;
                }
                assert!(known(&k), "sans traduction : {k}");
                seen += 1;
            }
        }
        assert!(seen > 150, "{seen}");
        for (k, t) in TABLE {
            for x in t {
                assert_eq!(x.matches("{}").count(), k.matches("{}").count(), "{k}");
                assert!(!x.trim().is_empty());
            }
        }
    }

    #[test]
    fn languages_and_values() {
        assert_eq!(Lang::from_tag("de-CH"), Lang::De);
        assert_eq!(Lang::from_tag("fr_CH.UTF-8"), Lang::Fr);
        assert_eq!(Lang::from_tag("pt-BR"), Lang::En);
        assert_eq!(fill("{} et {}.", &[&1, &"deux"]), "1 et deux.");
        assert_eq!(serde_json::to_string(&Lang::It).unwrap(), "\"it\"");
    }
}
