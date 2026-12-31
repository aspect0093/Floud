<?php

declare(strict_types=1);

namespace Pterodactyl\Http\Resources\Api\Admin;

use Illuminate\Http\Request;
use Pterodactyl\Services\Extensions\ExtensionManifest;
use Pterodactyl\Services\Themes\ThemeRepository;

/**
 * A theme as the admin Themes page lists it; a null manifest is the built-in Obsidian Blue theme.
 *
 * @extends AdminResource<array{theme: ExtensionManifest|null, icon_url: string|null, enabled: bool, active: bool, previewing: bool, problem: string|null}>
 */
class ThemeResource extends AdminResource
{
    private const string BUILTIN_NAME = 'Obsidian Blue';

    private const string BUILTIN_DESCRIPTION = 'The default Obsidian Blue look: near-black surfaces, a #258EFF accent, and clear success and danger states.';

    public function resourceName(): string
    {
        return 'theme';
    }

    public function toArray(Request $request): array
    {
        $theme = $this->resource['theme'];

        return [
            'id' => $theme->id ?? ThemeRepository::CLASSIC,
            'name' => $theme?->name ?? self::BUILTIN_NAME,
            'version' => $theme?->version,
            'description' => $theme === null ? self::BUILTIN_DESCRIPTION : $theme->description,
            'author' => $theme?->author,
            'icon' => $theme?->iconName(),
            'icon_url' => $theme === null ? self::builtinIconUrl() : $this->resource['icon_url'],
            'builtin' => $theme === null,
            'enabled' => $this->resource['enabled'],
            'active' => $this->resource['active'],
            'previewing' => $this->resource['previewing'],
            'extends' => $theme?->theme?->extends,
            'settings_count' => count($theme?->theme->settings ?? []),
            'problem' => $this->resource['problem'],
        ];
    }

    /**
     * The built-in theme's mark: its background and accent as a small SVG, so the card shows
     * the colours instead of a generic icon.
     */
    private static function builtinIconUrl(): string
    {
        $svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">'
            .'<rect width="32" height="32" rx="4" fill="#000000"/>'
            .'<path d="M16 5 27 16 16 27 5 16Z" fill="none" stroke="#258EFF" stroke-width="3"/>'
            .'<path d="M16 11v10M11 16h10" stroke="#258EFF" stroke-width="3" stroke-linecap="round"/>'
            .'</svg>';

        return 'data:image/svg+xml,'.rawurlencode($svg);
    }
}
