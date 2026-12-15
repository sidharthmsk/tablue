/**
 * The emoji the icon picker offers, each with the words its search matches.
 * Any other emoji can still be typed or pasted into the search.
 */
const DATA = `
💰 money bag cash finance budget
💵 dollar money cash bill
💳 card credit payment
🧾 receipt invoice bill expense
📈 chart up growth stocks trend
📉 chart down decline
📊 bar chart stats report analytics
💼 briefcase work business job
🏦 bank finance
🪙 coin money
📁 folder files
📂 folder open files
🗂️ dividers index files
🗃️ card file box archive
🗄️ cabinet filing archive
📋 clipboard list tasks
📝 memo note write
📄 page document doc
📑 tabs bookmark pages
📌 pin pushpin
📎 paperclip attachment
✏️ pencil edit
🖊️ pen write
📒 ledger notebook
📓 notebook notes
📔 notebook journal diary
📕 book red
📗 book green
📘 book blue
📙 book orange
📚 books library reading
🔖 bookmark
🏷️ label tag
📅 calendar date schedule
📆 calendar tear off schedule
🗓️ calendar spiral planner
⏰ alarm clock time reminder
⏱️ stopwatch timer
⌛ hourglass time
🕒 clock time
✅ check done complete
☑️ checkbox done
✔️ check mark
❌ cross no cancel
⚠️ warning caution
❗ exclamation important
❓ question help
💡 idea bulb light
🎯 target goal aim
🚀 rocket launch ship
⭐ star favorite
🌟 star glowing
✨ sparkles new magic
🔥 fire hot trending
⚡ lightning bolt fast power
💎 gem diamond premium
🏆 trophy win award
🥇 medal gold first
🎉 party celebration tada
🎁 gift present
🛒 cart shopping store
🛍️ shopping bags
📦 package box shipping delivery order
🚚 truck delivery shipping
✈️ airplane travel flight
🧳 luggage travel trip
🗺️ map travel
📍 location pin place
🏠 house home
🏢 office building company
🏪 store shop
🏫 school education
🏥 hospital health
🏗️ construction build
🔧 wrench tool fix settings
🔨 hammer tool build
🛠️ tools hammer wrench
⚙️ gear settings cog
🔑 key password access
🔒 lock secure private
🔓 unlock open
🛡️ shield security
🔍 search magnifier find
🔗 link chain url
💻 laptop computer code
🖥️ desktop computer
⌨️ keyboard typing
🖱️ mouse computer
📱 phone mobile
☎️ telephone call
📞 phone receiver call
📧 email mail
✉️ envelope mail letter
📨 incoming mail
📮 postbox mail
📣 megaphone marketing announce
📢 loudspeaker announcement
🔔 bell notification
💬 speech chat message comment
🗨️ speech bubble
👤 person user contact
👥 people users team contacts
🧑‍💻 developer coder technologist
👩‍💼 office worker manager
🤝 handshake deal partner client
👋 wave hello
👍 thumbs up like
👀 eyes look review
🧠 brain think
❤️ heart love red
🧡 heart orange
💛 heart yellow
💚 heart green
💙 heart blue
💜 heart purple
🖤 heart black
🤍 heart white
🎨 palette art design
🖌️ paintbrush art
📷 camera photo
🎬 clapper film video movie
🎵 music note song
🎧 headphones music audio podcast
🎙️ microphone podcast record
📺 television tv
🎮 game controller gaming
🎲 dice game
🧩 puzzle piece
⚽ soccer football sport
🏀 basketball sport
🏃 runner running exercise
🏋️ weight lifting gym fitness
🧘 yoga meditation
🚴 cycling bike
🍎 apple fruit food
🍕 pizza food
🍔 burger food
🥗 salad food healthy
☕ coffee tea drink
🍵 tea drink
🍺 beer drink
🍷 wine drink
🍰 cake dessert
🍳 cooking egg breakfast recipe
🌱 seedling plant growth
🌳 tree nature
🌸 blossom flower
🌻 sunflower flower
🍀 clover luck
🌍 globe earth world
🌙 moon night
☀️ sun weather
🌈 rainbow
❄️ snowflake cold winter
🌊 wave ocean water
🐶 dog pet
🐱 cat pet
🦊 fox animal
🐻 bear animal
🐼 panda animal
🦁 lion animal
🐝 bee
🦋 butterfly
🐢 turtle slow
🐙 octopus
🤖 robot bot ai automation
👾 alien monster game
🧪 test tube lab experiment
🔬 microscope science research
🧬 dna science
💊 pill medicine health
🩺 stethoscope health doctor
🧹 broom clean
🧺 basket laundry
🛏️ bed sleep
🚗 car vehicle
🚲 bicycle bike
🚆 train travel
⛽ fuel gas
🔋 battery power
🔌 plug electric
💾 floppy save disk
💿 disc cd
🗑️ trash waste delete
📥 inbox tray
📤 outbox tray
🔄 arrows refresh sync repeat
➕ plus add
🟥 red square
🟧 orange square
🟨 yellow square
🟩 green square
🟦 blue square
🟪 purple square
⬛ black square
⬜ white square
🔴 red circle
🟠 orange circle
🟡 yellow circle
🟢 green circle
🔵 blue circle
🟣 purple circle
1️⃣ one number
2️⃣ two number
3️⃣ three number
#️⃣ hash number
🇮🇳 india flag
🇺🇸 united states usa flag
🇬🇧 united kingdom uk flag
🏳️ white flag
🏁 checkered flag finish race
`;

export interface EmojiEntry {
  emoji: string;
  words: string;
}

export const EMOJIS: readonly EmojiEntry[] = DATA.trim()
  .split('\n')
  .map((line) => {
    const space = line.indexOf(' ');
    return { emoji: line.slice(0, space), words: line.slice(space + 1) };
  });

/**
 * The query itself, when it's one emoji that could be an icon: the server's
 * rule, so a pasted emoji outside the list still works. Otherwise null.
 */
export function typedEmoji(query: string): string | null {
  const value = query.trim();
  if (!value || value.length > 64 || [...value].length > 16) return null;
  for (const c of value) {
    if (/[\p{Cc}\s]/u.test(c)) return null;
    if (c.charCodeAt(0) < 128 && !/[0-9#*]/.test(c)) return null;
  }
  if (!/[^\x00-\x7f]/.test(value)) return null;
  // Text in another script isn't an emoji.
  if (/[\p{L}\p{N}]/u.test(value.replace(/[0-9#*]/g, ''))) return null;
  return value;
}

/** Emoji whose words start with every word of the query, in list order; all of them for an empty query. */
export function searchEmoji(query: string, list: readonly EmojiEntry[] = EMOJIS): EmojiEntry[] {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [...list];
  const typed = typedEmoji(query);
  if (typed) return list.filter((e) => e.emoji === typed);
  return list.filter((e) => {
    const words = e.words.split(' ');
    return terms.every((t) => words.some((w) => w.startsWith(t)));
  });
}
