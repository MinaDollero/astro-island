// The Settings window in Arabic (1.8): Settings › General › Language. The page stays as 1.7 wrote
// it, in English; this layer puts the Arabic text over it, right to left, and follows every text
// the page writes later (statuses, the stepper values, the plugin list). English comes back the
// same way, without reloading. Names stay as they are: Astro Island, Ko-fi, InstaPay, GitHub.
(() => {
  const AR = {
    // window and sidebar
    'Astro Island Settings': 'إعدادات Astro Island',
    'General': 'عام',
    'Island': 'الجزيرة',
    // Widgets (1.8)
    'Widgets': 'الويدجات',
    'Desktop widgets': 'ويدجات سطح المكتب',
    'Show widgets on the desktop': 'إظهار الويدجات على سطح المكتب',
    'Glass cards under your windows, drawn by Astro itself. Drag them anywhere; near each other they line up': 'بطاقات زجاجية تحت نوافذك يرسمها Astro بنفسه. اسحبها إلى أي مكان، وحين تقترب من بعضها تصطف تلقائيًا',
    'Layout': 'الترتيب',
    'Widgets in the layout': 'ويدجات الترتيب',
    'More widgets': 'ويدجات أخرى',
    'Put them back in place': 'إعادتها إلى مكانها',
    'The layout to the top-right corner of the screen': 'يعود الترتيب إلى أعلى يمين الشاشة',
    'Reset places': 'إعادة الأماكن',
    'Click a widget below to put it on your desktop. Drag it there to place it; right-click it for more': 'اضغط على أي ويدجت بالأسفل ليظهر على سطح المكتب، واسحبه هناك لتضعه حيث تريد، وانقر عليه بالزر الأيمن لخيارات أكثر',
    'On your desktop': 'على سطح المكتب',
    'Add': 'إضافة',
    'Update ready': 'التحديث جاهز',
    'A new version of Astro Island is ready to install': 'إصدار جديد من Astro Island جاهز للتثبيت',
    'Update now': 'حدّث الآن',
    'Check for updates': 'البحث عن تحديثات',
    'Check now': 'ابحث الآن',
    'Checking…': 'جارٍ البحث…',
    'Version': 'الإصدار',
    'You have the latest version': 'لديك أحدث إصدار',
    'A new version is ready': 'إصدار جديد جاهز',
    "Couldn't check. Check your internet connection and try again": 'تعذّر البحث. تأكد من اتصالك بالإنترنت وحاول مرة أخرى',
    'Updating…': 'جارٍ التحديث…',
    'Coming soon': 'قريبًا',
    'Today': 'اليوم',
    'Add a widget': 'أضف ويدجت',
    'Add a ready group': 'أضف مجموعة جاهزة',
    'On desktop': 'على سطح المكتب',
    'Ungroup': 'فك المجموعة',
    'Group': 'مجموعة',
    'Nothing on your desktop yet. Add a widget below': 'لا شيء على سطح المكتب بعد. أضف ويدجت من الأسفل',
    'Every widget to the first clear place from the top-right corner of the screen': 'تعود كل الويدجات إلى أول مكان خالٍ من أعلى يمين الشاشة',
    'Work': 'العمل',
    'Agpeya': 'الأجبية',
    'Full board': 'لوحة كاملة',
    'PC': 'الجهاز',
    'Choose a layout or widgets to see them here': 'اختر ترتيبًا أو ويدجات لتظهر هنا',
    'Preview': 'معاينة',
    'Wide': 'عريض',
    'Small': 'صغير',
    'Empty': 'فارغ',
    'No layout': 'بلا ترتيب',
    '1 wide, 2 small': 'عريض واثنان صغيران',
    '1 wide, 4 small': 'عريض وأربعة صغيرة',
    '2 wide, 2 small': 'عريضان واثنان صغيران',
    '2 wide, 4 small': 'عريضان وأربعة صغيرة',
    '4 small': 'أربعة صغيرة',
    '3 wide': 'ثلاثة عريضة',
    'Next Agpeya hour': 'ساعة الأجبية القادمة',
    'Agpeya hours': 'صلوات الأجبية',
    'Day name': 'اسم اليوم',
    'Day and date': 'اليوم والتاريخ',
    'Month': 'التقويم الشهري',
    "Today's tasks": 'مهام اليوم',
    'Moon': 'طور القمر',
    'Focus timer': 'مؤقت التركيز',
    'Water bottle': 'زجاجة الماء',
    'PC pulse': 'نبض الجهاز',
    'Themes': 'المظاهر',
    'Companion': 'الرفيق',
    'Bible': 'الكتاب المقدس',
    'Alerts & Privacy': 'التنبيهات والخصوصية',
    'Connections': 'الاتصالات',
    'Plugins': 'الإضافات',
    'Support': 'الدعم',
    'Astro': 'Astro',
    'Coming Soon': 'قريبًا',
    'Astro Island on Facebook': 'Astro Island على فيسبوك',
    'Facebook': 'فيسبوك',
    'Telegram': 'تيليجرام',
    'opens the island': 'لفتح الجزيرة',
    'No matching settings': 'لا توجد إعدادات مطابقة',
    'Minimize': 'تصغير',
    'Close': 'إغلاق',
    'Pages': 'الصفحات',
    'Search': 'بحث',
    'Saved': 'تم الحفظ',
    // General
    'Language': 'اللغة',
    'Show island': 'إظهار الجزيرة',
    'Start with Windows': 'التشغيل مع Windows',
    'Managed by Windows for the Store version': 'يتحكم فيه Windows في نسخة المتجر',
    'Open startup apps': 'فتح تطبيقات بدء التشغيل',
    'Orientation': 'الاتجاه',
    'Time format': 'تنسيق الوقت',
    '12-hour': '12 ساعة',
    '24-hour': '24 ساعة',
    'Horizontal': 'أفقي',
    'Vertical': 'رأسي',
    'In the browser': 'في المتصفح',
    'Address bar': 'شريط العنوان',
    'Stay in place': 'البقاء في مكانها',
    'Thin line': 'خط رفيع',
    'Show on the taskbar': 'العرض في شريط المهام',
    "Astro's eyes and what matters now on the taskbar, beside the weather: media, the next Agpeya hour, performance": 'عينا Astro وأهم ما يجري الآن في شريط المهام بجوار الطقس: الوسائط، وساعة الأجبية القادمة، والأداء',
    'A thin line over the tabs; point at it to open the island': 'خط رفيع فوق علامات التبويب؛ أشِر إليه لتُفتح الجزيرة',
    'Moves into the address bar, from its default place at the top': 'تنتقل إلى شريط العنوان من مكانها المعتاد في الأعلى',
    'Stays where it is; clicks go to the tabs below': 'تبقى في مكانها، وتصل النقرات إلى علامات التبويب أسفلها',
    'Hide in full screen': 'الإخفاء في وضع ملء الشاشة',
    'Mute ads automatically': 'كتم الإعلانات تلقائيًا',
    'Phone Link': 'ربط الهاتف',
    'Phone notifications on this PC': 'إشعارات الهاتف على هذا الكمبيوتر',
    'Opens port 47823 on your home network; pair from the island\'s Phone tab. Off by default': 'يفتح المنفذ 47823 على شبكتك المنزلية؛ اربط الهاتف من تبويب الهاتف في الجزيرة. متوقف افتراضيًا',
    'Artwork background (experimental)': 'خلفية صورة الألبوم (تجريبي)',
    'Tints the island background with colours from the album art': 'خلفية تجريبية من ألوان صورة الألبوم',
    'Best-effort: mutes the browser during likely ads. It can guess wrong, muting a real clip or missing an ad': 'محاولة تلقائية لكتم صوت المتصفح أثناء الإعلانات المحتملة، وقد يخطئ أحيانًا فيكتم مقطعًا حقيقيًا أو يفوّت إعلانًا',
    'Auto-update': 'التحديث التلقائي',
    'Position': 'الموضع',
    'Reset': 'إعادة الضبط',
    'Performance': 'الأداء',
    'Remove blur': 'إزالة التمويه',
    'A solid island; the screen is not captured': 'جزيرة بلون ثابت، ولا تُلتقط الشاشة',
    'Remove animations': 'إزالة الحركات',
    'Freeze glass while closed': 'تثبيت الزجاج أثناء الإغلاق',
    'The glass refreshes only while the island is open': 'لا يتجدد الزجاج إلا والجزيرة مفتوحة',
    'Battery saver': 'توفير البطارية',
    'Turns all three on when the battery runs low': 'يشغّل الخيارات الثلاثة عند انخفاض البطارية',
    'Below': 'أقل من',
    'No battery': 'لا توجد بطارية',
    'Location': 'الموقع',
    'City': 'المدينة',
    'Auto': 'تلقائي',
    'Use auto': 'استخدام التلقائي',
    'Search for a city': 'ابحث عن مدينة',
    'Searching…': 'جارٍ البحث…',
    'Search failed. Check your connection.': 'تعذّر البحث. تحقق من اتصالك.',
    'No results': 'لا توجد نتائج',
    // Island
    'Size': 'الحجم',
    'Island size': 'حجم الجزيرة',
    'Scales the whole island, from 75% to 200%': 'يكبّر الجزيرة كلها أو يصغّرها، من 75% إلى 200%',
    'Tabs': 'علامات التبويب',
    'Media': 'الوسائط',
    'Apps': 'التطبيقات',
    'Shelf': 'الرف',
    'Agpeya': 'الأجبية',
    'Timer': 'المؤقت',
    'System': 'النظام',
    'Keep at least one tab': 'أبقِ علامة تبويب واحدة على الأقل',
    'Collapsed': 'وهي مغلقة',
    'Clock & weather': 'الساعة والطقس',
    'CPU & memory': 'المعالج والذاكرة',
    'Next Agpeya hour': 'ساعة الأجبية التالية',
    'Coming soon': 'قريبًا',
    'Play': 'تشغيل',
    'Stop': 'إيقاف',
    'Choose file': 'اختيار ملف',
    'Default': 'الافتراضي',
    'Internet speed': 'سرعة الإنترنت',
    'Slow internet': 'بطء الإنترنت',
    'When the ping stays over 200 ms for a minute': 'عندما يزيد زمن الاستجابة على 200 ملّي ثانية لمدة دقيقة',
    'Now playing': 'قيد التشغيل',
    'Show media': 'إظهار الوسائط',
    'Title': 'العنوان',
    'New track card': 'بطاقة المقطع الجديد',
    'Open apps first': 'التطبيقات المفتوحة أولًا',
    'Apps with a window open come first in the Apps tab': 'تظهر التطبيقات التي لها نافذة مفتوحة أولًا في تبويب التطبيقات',
    // Themes
    'Give the island a new look. Every theme is free, and none of them makes Astro Island heavier; solid themes are even lighter.': 'امنح الجزيرة مظهرًا جديدًا. جميع المظاهر مجانية، ولا يزيد أيٌّ منها من استهلاك Astro Island، والمظاهر ذات اللون الثابت أخف.',
    'Theme': 'المظهر',
    'Lighter': 'أخف',
    'Original Astro': 'Astro الأصلي',
    'Liquid glass': 'زجاج سائل',
    'Bakka': 'بكّة',
    'Deep green and gold': 'أخضر داكن وذهبي',
    'Outline': 'الإطار',
    'Glass with a clean line': 'زجاج بخط واضح',
    'Midnight': 'منتصف الليل',
    'Pure black': 'أسود خالص',
    'Forest': 'الغابة',
    'Pine green': 'أخضر الصنوبر',
    'Snow': 'الثلج',
    'Winter glass': 'زجاج شتوي',
    'Cat': 'القطة',
    'Little ears, paws for eyes': 'أذنان صغيرتان، وعينان كالمخالب',
    'Galaxy': 'المجرة',
    'Violet sky and stars': 'سماء بنفسجية ونجوم',
    'Aurora': 'الشفق القطبي',
    'Northern lights': 'أضواء الشمال',
    'Ocean': 'المحيط',
    'Deep blue waves': 'أمواج زرقاء عميقة',
    'Nody': 'نودي',
    'Sakura pink, flowers for eyes': 'وردي الساكورا، وعينان كالزهور',
    'Lava': 'الحمم',
    'Glowing embers': 'جمر متوهج',
    'Retro': 'كلاسيكي',
    'Pixel green': 'أخضر البكسل',
    'Madar': 'مدار',
    'Graphite and mint': 'رمادي فحمي ولمسة نعناعية',
    'Liquid Glass': 'زجاج سائل',
    'Frosted look, no screen capture': 'مظهر زجاجي دون التقاط الشاشة',
    'Liquid Glass Live': 'زجاج سائل حي',
    'Real see-through blur': 'شفافية حقيقية مع تمويه',
    // Companion
    'Astro': 'Astro',
    'Eyes': 'العينان',
    'Focus sessions': 'جلسات التركيز',
    'Celebrations': 'الاحتفالات',
    'Moments': 'لحظات',
    'Morning brief': 'موجز الصباح',
    'Welcome back': 'الترحيب بالعودة',
    'Break reminders': 'تذكير بالاستراحة',
    'Network': 'الشبكة',
    'Smart clipboard': 'الحافظة الذكية',
    'Links, colors, math': 'الروابط والألوان والعمليات الحسابية',
    'Water': 'الماء',
    'Water reminder': 'تذكير بشرب الماء',
    'Every': 'كل',
    'Daily goal': 'الهدف اليومي',
    'Less': 'أقل',
    'More': 'أكثر',
    // Bible
    'Bible verse': 'آية من الكتاب المقدس',
    'A random verse from psalia.com, on the island at the times below': 'آية عشوائية من psalia.com، تظهر على الجزيرة في الأوقات التالية',
    'Show one now': 'اعرض واحدة الآن',
    'Add a time': 'أضف وقتًا',
    'Remove': 'احذف',
    'No times — add one below': 'لا توجد أوقات — أضف واحدًا بالأسفل',
    // Alerts & Privacy
    'Alerts': 'التنبيهات',
    'Volume': 'مستوى الصوت',
    'Brightness': 'السطوع',
    'Battery': 'البطارية',
    'Keyboard language': 'لغة لوحة المفاتيح',
    'Caps Lock': 'Caps Lock',
    'News from Astro Island': 'أخبار Astro Island',
    'Plugins, updates and news from the Astro Island team. Nothing is sent from your PC.': 'إضافات وتحديثات وأخبار من فريق Astro Island. لا يُرسل أي شيء من جهازك.',
    'App notifications on the island': 'إشعارات التطبيقات على الجزيرة',
    "WhatsApp, Telegram and other apps. Turn off Windows' own banners to see each one once": 'واتساب وتيليجرام وغيرهما. أوقف لافتات Windows لترى كل إشعار مرة واحدة',
    'Screenshots': 'لقطات الشاشة',
    'Save screenshots to Shelf': 'حفظ لقطات الشاشة على الرف',
    'The file stays where it was saved': 'يبقى الملف حيث حُفظ',
    'Keep on Shelf': 'البقاء على الرف',
    'Privacy': 'الخصوصية',
    'Mic & camera dots': 'نقاط الميكروفون والكاميرا',
    'Clipboard history': 'سجل الحافظة',
    'Kept in memory only': 'يُحفظ في الذاكرة فقط',
    'Saved on this PC only, never uploaded; clear it any time': 'يُحفظ على هذا الجهاز فقط، ولا يُرفع أبدًا؛ يمكنك مسحه في أي وقت',
    // Connections
    'Calendar': 'التقويم',
    'Upcoming meetings': 'الاجتماعات القادمة',
    'Save': 'حفظ',
    'Status': 'الحالة',
    'Not linked': 'غير مرتبط',
    'Linked · nothing in the next 24 h': 'مرتبط · لا شيء خلال 24 ساعة القادمة',
    'Use an https:// or webcal:// link': 'استخدم رابطًا يبدأ بـ https:// أو webcal://',
    'Connecting…': 'جارٍ الاتصال…',
    'How to get the link': 'كيف تحصل على الرابط',
    'Google:': 'Google:',
    'Settings › your calendar › Secret address in iCal format': 'الإعدادات › تقويمك › العنوان السري بتنسيق iCal',
    'Outlook:': 'Outlook:',
    'Settings › Calendar › Shared calendars › Publish (ICS)': 'الإعدادات › التقويم › التقويمات المشتركة › النشر (ICS)',
    'iCal link (https://… .ics)': 'رابط iCal (https://… .ics)',
    'Downloads': 'التنزيلات',
    'IDM Nova downloads': 'تنزيلات IDM Nova',
    'Browser downloads': 'تنزيلات المتصفح',
    'Chrome, Edge, Firefox and others': 'Chrome وEdge وFirefox وغيرها',
    'Download alerts': 'تنبيهات التنزيل',
    'Download folders': 'مجلدات التنزيل',
    'Where your browser saves files': 'حيث يحفظ متصفحك الملفات',
    'Windows Downloads': 'مجلد التنزيلات في Windows',
    'Remove folder': 'إزالة المجلد',
    'Add folder': 'إضافة مجلد',
    'Troubleshooting': 'استكشاف الأخطاء',
    'System helper': 'مساعد النظام',
    'Running': 'يعمل',
    'Starting…': 'جارٍ التشغيل…',
    'Stopped': 'متوقف',
    'Allow Astro Island in your antivirus, then restart it': 'اسمح لـ Astro Island في برنامج الحماية، ثم أعد تشغيله',
    'Error log': 'سجل الأخطاء',
    'Open': 'فتح',
    'Copy report': 'نسخ التقرير',
    'Report copied': 'نُسخ التقرير',
    'All settings': 'جميع الإعدادات',
    'Reset to defaults': 'استعادة الإعدادات الافتراضية',
    'Done': 'تم',
    'Show': 'إظهار',
    // Plugins
    'Extra features you add only if you want them. Every plugin is checked before it installs.': 'ميزات إضافية تضيفها إن شئت. تُفحص كل إضافة قبل تثبيتها.',
    'All': 'الكل',
    'Installed': 'المثبتة',
    'Loading…': 'جارٍ التحميل…',
    'Install from a file…': 'التثبيت من ملف…',
    'No plugins installed yet': 'لم تُثبَّت أي إضافة بعد',
    "Can't reach the plugin list. Check your connection.": 'تعذّر الوصول إلى قائمة الإضافات. تحقق من اتصالك.',
    'Installing…': 'جارٍ التثبيت…',
    'Install': 'تثبيت',
    'Remove': 'إزالة',
    'On': 'مفعّلة',
    'Install failed': 'تعذّر التثبيت',
    'Removed': 'أُزيلت',
    // the built-in Tasks plugin (1.8.3)
    'Tasks': 'المهام',
    'A to-do list on the island: due times, reminders and priority tags': 'قائمة مهام على الجزيرة: مواعيد وتذكيرات ووسوم للأولوية',
    // Support
    'Astro Island is free, with no ads, and always will be. If it makes your day a little better:': 'Astro Island مجاني وبلا إعلانات، وسيبقى كذلك دائمًا. إن جعل يومك أجمل قليلًا:',
    'Buy us a coffee': 'اشترِ لنا قهوة',
    'Ko-fi · cards and PayPal': 'Ko-fi · البطاقات وPayPal',
    'From Egypt': 'من مصر',
    'Star on GitHub': 'نجمة على GitHub',
    'Free, and it helps others find Astro Island': 'مجانية، وتساعد الآخرين على اكتشاف Astro Island',
    '⭐ Star': '⭐ نجمة',
    // one-line descriptions under every row title
    'The island at the top of your screen': 'الجزيرة في أعلى شاشتك',
    'Astro Island opens when you sign in': 'يفتح Astro Island عند تسجيل الدخول',
    'Lay the island flat or stand it upright': 'اجعل الجزيرة أفقية أو رأسية',
    'Steps aside while a game or video fills the screen': 'تختفي أثناء لعبة أو فيديو بملء الشاشة',
    'New versions install on their own': 'تُثبَّت الإصدارات الجديدة تلقائيًا',
    'Put the island back where it started': 'أعد الجزيرة إلى مكانها الأصلي',
    'The island opens and closes without motion': 'تُفتح الجزيرة وتُغلق دون حركة',
    'The battery level that turns the saver on': 'مستوى البطارية الذي يشغّل التوفير',
    'The language of this Settings window': 'لغة نافذة الإعدادات هذه',
    'How times are written on the island': 'كيف تُكتب الأوقات على الجزيرة',
    "The time and weather while it's closed": 'الوقت والطقس وهي مغلقة',
    "Processor and memory use while it's closed": 'استخدام المعالج والذاكرة وهي مغلقة',
    "The next Agpeya hour while it's closed": 'ساعة الأجبية التالية وهي مغلقة',
    'Taskbar view': 'العرض في شريط المهام',
    // One-click mode + Bluetooth
    'One-click mode': 'وضع النقرة الواحدة',
    'Opens on click, not on hover': 'تُفتح بالنقر، لا بمرور المؤشر',
    'Off: hovering opens the island, as today': 'متوقف: مرور المؤشر يفتح الجزيرة كما هو الحال اليوم',
    'On: hover does nothing; a click opens the island': 'مفعّل: مرور المؤشر لا يفعل شيئًا؛ النقرة تفتح الجزيرة',
    'Bluetooth': 'البلوتوث',
    'Bluetooth devices': 'أجهزة البلوتوث',
    'Paired devices, connection state and battery where Windows reports it': 'الأجهزة المقترنة وحالة الاتصال والبطارية حيث يبلّغ Windows عنها',
    'Pairing': 'الاقتران',
    'Pairing and unpairing stay in Windows Settings': 'الاقتران وإلغاؤه يبقيان في إعدادات Windows',
    'Open Windows Bluetooth': 'افتح بلوتوث Windows',
    'Connected': 'متصل',
    'Paired, not connected': 'مقترن، غير متصل',
    'Connect': 'اتصال',
    'Disconnect': 'قطع الاتصال',
    'no battery reported by Windows': 'لا توجد بطارية يبلّغ عنها Windows',
    'This PC has no Bluetooth radio, so there is nothing to show.': 'هذا الكمبيوتر ليس فيه بلوتوث، فلا شيء لعرضه.',
    'Bluetooth is turned off on this PC.': 'البلوتوث متوقف على هذا الكمبيوتر.',
    'No paired Bluetooth devices. Pair one in Windows Settings.': 'لا أجهزة بلوتوث مقترنة. اقرن جهازًا في إعدادات Windows.',
    // Licence row (Settings > General)
    'Licence': 'الترخيص',
    'Manage': 'إدارة',
    'Activate': 'تفعيل',
    'Checking…': 'جارٍ التحقق…',
    'Remove this device': 'إزالة هذا الجهاز',
    'Free - no key': 'مجاني - بدون مفتاح',
    'Trial': 'تجربة مجانية',
    'Trial ended - add a key': 'انتهت التجربة - أضف مفتاحًا',
    'Pro features are on for the trial. Add a key to keep them.': 'مزايا Pro مفعّلة خلال التجربة. أضف مفتاحًا للاحتفاظ بها.',
    'The trial has ended. Type your key to turn Pro features back on.': 'انتهت التجربة. اكتب مفتاحك لإعادة تفعيل مزايا Pro.',
    'Pro': 'Pro',
    'Pro - lifetime': 'برو — مدى الحياة',
    'Key expired': 'انتهى المفتاح',
    'This key is in use on another machine': 'هذا المفتاح مستخدم على جهاز آخر',
    'This key was not recognised': 'لم يتم التعرف على هذا المفتاح',
    'This key is not active': 'هذا المفتاح غير مفعّل',
    'The licence reply could not be verified': 'تعذّر التحقق من رد الترخيص',
    'Could not check the licence for over a week - Pro features are off until it can': 'تعذّر التحقق من الترخيص منذ أكثر من أسبوع - مزايا Pro متوقفة حتى يتم التحقق',
    'Could not reach the licence server yet': 'تعذّر الوصول إلى خادم الترخيص بعد',
    'Checking the licence…': 'جارٍ التحقق من الترخيص…',
    'This key is already active on another machine. Free it from the panel, then activate here.': 'هذا المفتاح مفعّل بالفعل على جهاز آخر. حرّره من اللوحة ثم فعّله هنا.',
    'Type your key to turn on Pro features on this device.': 'اكتب مفتاحك لتفعيل مزايا Pro على هذا الجهاز.',
    'That key does not look right. It should look like ASTRO-XXXX-XXXX-XXXX-XXXX.': 'هذا المفتاح لا يبدو صحيحًا. يجب أن يكون على شكل ASTRO-XXXX-XXXX-XXXX-XXXX.',
    'Licence removed from this device': 'أُزيل الترخيص من هذا الجهاز',
    'Diagnostics': 'التشخيص',
    'EXPERIMENTAL': 'تجريبي',
    "Measures the app's own CPU and memory for 30 seconds": 'يقيس استهلاك التطبيق للمعالج والذاكرة لمدة 30 ثانية',
    'Idle': 'خامل',
    'Lyrics': 'الكلمات',
    'Browser': 'المتصفح',
    'Run check': 'تشغيل الفحص',
    'Measuring…': 'جارٍ القياس…',
    'Measuring for 30 seconds - leave the app in the chosen state.': 'القياس لمدة 30 ثانية - اترك التطبيق في الحالة المختارة.',
    'A check is already running.': 'يوجد فحص يعمل بالفعل.',
    'The check could not run.': 'تعذّر تشغيل الفحص.',
    'The report file could not be written.': 'تعذّرت كتابة ملف التقرير.',
    'Give the island a new look. Madar and Original Astro are free; the rest come with Pro.': 'امنح الجزيرة مظهرًا جديدًا. Madar وOriginal Astro مجانيان، والباقي مع Pro.',
    // Gaming page
    'Gaming': 'الألعاب',
    'Gaming mode': 'وضع الألعاب',
    'Start automatically when a game comes to the foreground': 'يبدأ تلقائيًا عندما تأتي لعبة إلى المقدمة',
    'Strip size': 'حجم الشريط',
    'Top center - clicks pass through': 'أعلى المنتصف - النقرات تمر من خلاله',
    'Slim': 'رفيع',
    'Balanced': 'متوازن',
    'Background transparency': 'شفافية الخلفية',
    'Text stays readable': 'يبقى النص مقروءًا',
    'Low overhead': 'استهلاك منخفض',
    'Refresh every two seconds instead of every second': 'التحديث كل ثانيتين بدلًا من كل ثانية',
    'CPU temperature': 'حرارة المعالج',
    'CPU & GPU temperature': 'حرارة المعالج وكارت الشاشة',
    'Libre Hardware Monitor is not installed or not running. Install it, run it, and turn on its WMI provider option.': 'Libre Hardware Monitor غير مثبّت أو غير مشغّل. ثبّته وشغّله وفعّل خيار مزوّد WMI فيه.',
    'Libre Hardware Monitor reports no CPU temperature sensor.': 'Libre Hardware Monitor لا يُظهر حساس حرارة للمعالج.',
    'Libre Hardware Monitor reports no GPU temperature sensor.': 'Libre Hardware Monitor لا يُظهر حساس حرارة لكارت الشاشة.',
    'Libre Hardware Monitor - balanced or wide - every 5s': 'Libre Hardware Monitor - متوازن أو عريض - كل 5 ثوانٍ',
    'Libre Hardware Monitor is not installed. Install it, run it, and turn on its WMI provider option.': 'Libre Hardware Monitor غير مثبّت. ثبّته وشغّله وفعّل خيار مزوّد WMI فيه.',
    'Libre Hardware Monitor is not running. Run it and turn on its WMI provider option.': 'Libre Hardware Monitor لا يعمل. شغّله وفعّل خيار مزوّد WMI فيه.',
    'Quiet play': 'لعب هادئ',
    'Silence alerts during play': 'إسكات التنبيهات أثناء اللعب',
    'Silence alerts during play. Gaming silences every notification, phone included, while a game is in front': 'إسكات التنبيهات أثناء اللعب. اللعب يُسكت كل الإشعارات، بما فيها الهاتف، أثناء وجود لعبة في المقدمة',
    'Do not disturb': 'عدم الإزعاج',
    'Stops every notification reaching the island, phone included — not queued for later': 'يوقف وصول كل الإشعارات إلى الجزيرة، بما فيها الهاتف — ولا تُحفظ لوقت لاحق',
    'Select an .exe again to remove it': 'اختر ملف .exe مرة أخرى لإزالته',
    'Choose files': 'اختر الملفات',
    'Latency (1.1.1.1)': 'زمن الاستجابة (1.1.1.1)',
    'Live stats': 'إحصاءات مباشرة',
    "The strip shows while a game is in front. Ctrl+Alt+G hides it, and brings it back. FPS needs an administrator ETW session, so it reads – here.": 'يظهر الشريط بينما لعبة في المقدمة. Ctrl+Alt+G يخفيه ويعيده. FPS يحتاج جلسة ETW بصلاحيات المسؤول، لذا يظهر – هنا.',
    "While it's a line, the closed island shows on the taskbar": 'وهي خط رفيع، تظهر الجزيرة المغلقة على شريط المهام',
    "Download, upload and ping while it's closed": 'التنزيل والرفع وزمن الاستجابة وهي مغلقة',
    "What's playing, on the closed island": 'ما يُشغَّل الآن، على الجزيرة المغلقة',
    'The track name beside the artwork': 'اسم المقطع بجوار صورة الألبوم',
    'A card when a new track starts': 'بطاقة عند بدء مقطع جديد',
    "Astro's eyes on the island": 'عينا Astro على الجزيرة',
    'Timed focus sessions with Astro': 'جلسات تركيز مؤقتة مع Astro',
    'Little celebrations on the island': 'احتفالات صغيرة على الجزيرة',
    'A short brief to start your day': 'موجز قصير لبداية يومك',
    'A greeting when you return': 'تحية عند عودتك',
    'A nudge to rest while you work': 'تذكير بالراحة أثناء العمل',
    'Cards when your connection changes': 'بطاقات عند تغيّر اتصالك',
    'A reminder to drink water, now and then': 'يذكّرك بشرب الماء على فترات',
    'How often the reminder comes': 'كل كم يأتي التذكير',
    'Glasses of water to aim for each day': 'عدد أكواب الماء المستهدف كل يوم',
    'Verse time': 'وقت الآية',
    'The island shows a verse at this time': 'تظهر آية على الجزيرة في هذا الوقت',
    'A card when the volume changes': 'بطاقة عند تغيّر مستوى الصوت',
    'A card when the brightness changes': 'بطاقة عند تغيّر السطوع',
    'Battery level and charging cards': 'بطاقات مستوى البطارية والشحن',
    'A card when the keyboard language changes': 'بطاقة عند تغيّر لغة لوحة المفاتيح',
    'A card when Caps Lock turns on or off': 'بطاقة عند تشغيل Caps Lock أو إيقافه',
    'A card when you take a screenshot': 'بطاقة عند أخذ لقطة شاشة',
    'How long screenshots stay on the Shelf': 'كم تبقى لقطات الشاشة على الرف',
    'Dots while your mic or camera is on': 'نقاط أثناء تشغيل الميكروفون أو الكاميرا',
    'Your next meetings on the island': 'اجتماعاتك القادمة على الجزيرة',
    'Whether your calendar is linked': 'ما إذا كان تقويمك مرتبطًا',
    'Downloads from IDM on the island': 'تنزيلات IDM على الجزيرة',
    'A card when a download finishes': 'بطاقة عند انتهاء التنزيل',
    'Watched for browser downloads': 'يُراقَب لتنزيلات المتصفح',
    'The helper behind media and system cards': 'المساعد خلف بطاقات الوسائط والنظام',
    'For reporting a problem': 'للإبلاغ عن مشكلة',
    'Every setting back to its default': 'إعادة كل الإعدادات إلى وضعها الافتراضي',
  };
  // Arabic counts: one, two, 3 to 10, 11 and up
  const count = (n, [one, two, few, many]) => {
    n = Number(n);
    if (n === 1) return one;
    if (n === 2) return two;
    return `${n} ${n % 100 >= 3 && n % 100 <= 10 ? few : many}`;
  };
  // texts the page builds with numbers or names in them
  const MONTHS = { January: 'يناير', February: 'فبراير', March: 'مارس', April: 'أبريل', May: 'مايو', June: 'يونيو', July: 'يوليو', August: 'أغسطس', September: 'سبتمبر', October: 'أكتوبر', November: 'نوفمبر', December: 'ديسمبر' };
  const PATTERNS = [
    [/^Place (\d+)$/, (m) => `المكان ${m[1]}`],
    [/^(\d+) glasses$/, (m) => count(m[1], ['كوب واحد', 'كوبان', 'أكواب', 'كوبًا'])],
    [/^(\d+) min$/, (m) => count(m[1], ['دقيقة واحدة', 'دقيقتان', 'دقائق', 'دقيقة'])],
    [/^(\d+) h$/, (m) => count(m[1], ['ساعة واحدة', 'ساعتان', 'ساعات', 'ساعة'])],
    [/^(\d+) s$/, (m) => count(m[1], ['ثانية واحدة', 'ثانيتان', 'ثوانٍ', 'ثانية'])],
    [/^⬇ ([\d,]+) installs · (.+)$/, (m) => `⬇ ${m[1]} تثبيت · ${m[2]}`],
    [/^Version (.+)$/, (m) => `الإصدار ${m[1]}`],
    [/^On now · battery (\d+)%$/, (m) => `مفعّل الآن · البطارية ${m[1]}%`],
    [/^Auto · (.+)$/, (m) => `تلقائي · ${m[1]}`],
    [/^Linked · next: (.+)$/, (m) => `مرتبط · التالي: ${m[1]}`],
    [/^Can't read it \((.+)\)$/, (m) => `تعذّرت قراءته (${m[1]})`],
    [/^(.+) theme$/, (m) => `مظهر ${AR[m[1]] || m[1]}`],
    [/^(.+) installed$/, (m) => `ثُبّتت ${m[1]}`],
    [/^⬇ ([\d,]+) installs$/, (m) => `⬇ ${m[1]} تثبيت`],
    [/^Additional games \((\d+)\)$/, (m) => `ألعاب إضافية (${m[1]})`],
    [/^(Connected|Paired, not connected) · Battery (\d+)%$/, (m) => `${m[1] === 'Connected' ? 'متصل' : 'مقترن، غير متصل'} · البطارية ${m[2]}%`],
    [/^(Connected|Paired, not connected) · no battery reported by Windows$/, (m) => `${m[1] === 'Connected' ? 'متصل' : 'مقترن، غير متصل'} · لا توجد بطارية يبلّغ عنها Windows`],
    [/^Pro until (\d+) (\w+) (\d+)$/, (m) => `Pro حتى ${m[1]} ${MONTHS[m[2]] || m[2]} ${m[3]}`],
    [/^Trial - ends (\d+) (\w+) (\d+)$/, (m) => `تجربة مجانية - تنتهي في ${m[1]} ${MONTHS[m[2]] || m[2]} ${m[3]}`],
    [/^Key expired on (\d+) (\w+) (\d+)$/, (m) => `انتهى المفتاح في ${m[1]} ${MONTHS[m[2]] || m[2]} ${m[3]}`],
    [/^Key (.+) on this device\.$/, (m) => `المفتاح ${m[1]} على هذا الجهاز.`],
    [/^Saved to (.+)$/, (m) => `حُفظ في ${m[1]}`],
  ];
  const ATTRS = ['placeholder', 'title', 'aria-label'];
  const tidy = (t) => t.replace(/\s+/g, ' ').trim();
  const arabic = (en) => {
    const key = tidy(en);
    if (!key) return null;
    if (AR[key] != null) return AR[key];
    for (const [re, fn] of PATTERNS) {
      const m = key.match(re);
      if (m) return fn(m);
    }
    return null;
  };

  let lang = 'en';
  const done = new Set(); // Arabic we wrote ourselves, so the observer leaves it alone
  // a text node keeps its English, so English can come back
  function textNode(n) {
    const now = n.nodeValue;
    if (lang === 'ar') {
      if (done.has(now)) return;
      const ar = arabic(now);
      if (ar == null) return;
      n.__en = now;
      const lead = now.match(/^\s*/)[0];
      const trail = now.match(/\s*$/)[0];
      const value = lead + ar + trail;
      done.add(value);
      n.nodeValue = value;
    } else if (n.__en != null) {
      if (done.has(now)) n.nodeValue = n.__en;
      n.__en = null;
    }
  }
  function element(el) {
    for (const a of ATTRS) {
      const v = el.getAttribute(a);
      if (v == null) continue;
      const keep = `data-en-${a}`;
      if (lang === 'ar') {
        if (done.has(v)) continue;
        const ar = arabic(v);
        if (ar == null) continue;
        el.setAttribute(keep, v);
        done.add(ar);
        el.setAttribute(a, ar);
      } else if (el.hasAttribute(keep)) {
        el.setAttribute(a, el.getAttribute(keep));
        el.removeAttribute(keep);
      }
    }
  }
  function walk(root) {
    if (root.nodeType === Node.TEXT_NODE) return textNode(root);
    if (root.nodeType !== Node.ELEMENT_NODE) return;
    if (root.closest?.('[data-no-i18n], script, style')) return;
    element(root);
    const it = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.parentElement?.closest('[data-no-i18n], script, style') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    for (let n = it.nextNode(); n; n = it.nextNode()) {
      if (n.nodeType === Node.TEXT_NODE) textNode(n);
      else element(n);
    }
  }

  function apply(next) {
    lang = next === 'ar' ? 'ar' : 'en';
    document.documentElement.lang = lang;
    document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr';
    document.documentElement.classList.toggle('lang-ar', lang === 'ar');
    walk(document.body);
    const t = arabic(document.title.__en || document.title);
    if (lang === 'ar' && t) { document.title.__en = document.title; document.title = t; }
    for (const b of document.querySelectorAll('[data-lang]')) b.setAttribute('aria-checked', String(b.dataset.lang === lang));
    document.documentElement.classList.remove('i18n-wait'); // i18n-early.js kept it hidden till now
  }

  // what the page writes later
  new MutationObserver((list) => {
    if (lang !== 'ar') return;
    for (const m of list) {
      if (m.type === 'characterData') textNode(m.target);
      else if (m.type === 'attributes') element(m.target);
      else m.addedNodes.forEach(walk);
    }
  }).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });

  for (const b of document.querySelectorAll('[data-lang]')) {
    b.addEventListener('click', () => {
      apply(b.dataset.lang);
      window.prefs.setFeatures({ prefsLang: b.dataset.lang });
    });
  }
  window.prefs.onFeatures((f) => { if (f && f.prefsLang && f.prefsLang !== lang) apply(f.prefsLang); });
  // (1.8.4) the app puts the language in the address (?lang=ar): applied now, before the first
  // paint, so Arabic never shows English first; the saved setting still has the last word
  if (new URLSearchParams(location.search).get('lang') === 'ar') apply('ar');
  window.prefs.features().then((f) => { if ((f?.prefsLang || 'en') !== lang) apply(f?.prefsLang); });
})();
