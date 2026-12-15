/** PHP is the one service that can be installed in several versions: `php`, `php83`, `php85`, ... */
export const isPhpId = (id: string): boolean => /^php\d*$/.test(id);

/** The default PHP service id: sites that name no version use it. */
export const DEFAULT_PHP = "php";
